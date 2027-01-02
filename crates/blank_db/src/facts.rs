use crate::Database;
use crate::audit;
use crate::dry_run;
use anyhow::Context;

/// Where a fact stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FactStatus {
    New,
    Prepared,
    Unhandled,
    Failed,
}

impl FactStatus {
    fn from_db(text: &str) -> anyhow::Result<Self> {
        match text {
            "new" => Ok(Self::New),
            "prepared" => Ok(Self::Prepared),
            "unhandled" => Ok(Self::Unhandled),
            "failed" => Ok(Self::Failed),
            other => anyhow::bail!("unknown fact status: {other}"),
        }
    }
}

/// Something read from what came in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    pub id: i64,
    pub kind: String,
    /// The typed values, as JSON text (an object).
    pub data: String,
    /// Where it came from, in words a person reads.
    pub source: String,
    /// The exact words it was read from, as JSON text (a list of pieces).
    pub quote: String,
    pub status: FactStatus,
    /// Why handling it failed, if it did.
    pub error: Option<String>,
}

type FactDbRow = (i64, String, String, String, String, String, Option<String>);

/// A fact to store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewFact {
    pub kind: String,
    pub data: String,
    pub source: String,
    pub quote: String,
}

/// What became of handling a fact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FactOutcome {
    /// The ids of the proposals prepared from it. May be empty.
    Prepared(Vec<i64>),
    /// The workspace has no function for facts of this kind. The fact is kept and can be handled later.
    NoHandler,
    /// The workspace's function failed or returned something Blank cannot use. Nothing was stored.
    Failed(String),
}

enum HandleResult {
    NoHandler,
    Refused(String),
    Prepared(String),
}

async fn record_fact_failure(
    db: &Database,
    id: i64,
    actor: &str,
    reason: &str,
) -> anyhow::Result<()> {
    let mut tx = db
        .core()
        .begin()
        .await
        .context("begin the failure transaction")?;
    sqlx::query(
        "UPDATE blank_core.facts SET status = 'failed', error = $2 WHERE id = $1 AND status <> 'prepared'",
    )
    .bind(id)
    .bind(reason)
    .execute(&mut *tx)
    .await
    .context("record the failed fact")?;
    audit::record(
        &mut tx,
        actor,
        "fact.failed",
        &format!("fact:{id}"),
        Some(reason),
    )
    .await?;
    tx.commit()
        .await
        .context("commit the failure transaction")?;
    Ok(())
}

impl Database {
    /// Stores a fact. `actor` is who read it. Nothing is prepared yet.
    pub fn record_fact(
        &self,
        actor: impl Into<String>,
        fact: NewFact,
    ) -> impl Future<Output = anyhow::Result<Fact>> + Send + 'static {
        let actor = actor.into();
        let db = self.clone();
        self.run(async move {
            let mut tx = db
                .core()
                .begin()
                .await
                .context("begin the fact transaction")?;
            let (id, kind, data, source, quote, status, error): FactDbRow = sqlx::query_as(
                "INSERT INTO blank_core.facts (actor, kind, data, source, quote) VALUES ($1, $2, $3::jsonb, $4, $5::jsonb) RETURNING id, kind, data::text, source, quote::text, status, error",
            )
            .bind(&actor)
            .bind(&fact.kind)
            .bind(&fact.data)
            .bind(&fact.source)
            .bind(&fact.quote)
            .fetch_one(&mut *tx)
            .await
            .context("store the fact")?;
            audit::record(
                &mut tx,
                &actor,
                "fact.recorded",
                &format!("fact:{id}"),
                None,
            )
            .await?;
            tx.commit()
                .await
                .context("commit the fact transaction")?;
            Ok(Fact {
                id,
                kind,
                data,
                source,
                quote,
                status: FactStatus::from_db(&status)?,
                error,
            })
        })
    }

    /// Every fact, newest first.
    pub fn facts(&self) -> impl Future<Output = anyhow::Result<Vec<Fact>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let rows: Vec<FactDbRow> = sqlx::query_as(
                "SELECT id, kind, data::text, source, quote::text, status, error FROM blank_core.facts ORDER BY id DESC",
            )
            .fetch_all(db.core())
            .await
            .context("read the facts")?;
            rows.into_iter()
                .map(|(id, kind, data, source, quote, status, error)| {
                    Ok(Fact {
                        id,
                        kind,
                        data,
                        source,
                        quote,
                        status: FactStatus::from_db(&status)?,
                        error,
                    })
                })
                .collect()
        })
    }

    /// Whether the workspace has a function for facts of this kind.
    pub fn handles_fact(
        &self,
        kind: impl Into<String>,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let kind = kind.into();
        let db = self.clone();
        self.run(async move {
            crate::lists::read_only(&db, async |conn| {
                let has: bool = sqlx::query_scalar("SELECT blank.has_handler($1)")
                    .bind(&kind)
                    .fetch_one(&mut *conn)
                    .await
                    .context("look for the workspace's function for a kind of fact")?;
                Ok(has)
            })
            .await
        })
    }

    /// Runs the workspace's own function for a stored fact and stores what it prepares.
    pub fn handle_fact(
        &self,
        id: i64,
        actor: impl Into<String>,
    ) -> impl Future<Output = anyhow::Result<FactOutcome>> + Send + 'static {
        let actor = actor.into();
        let db = self.clone();
        self.run(async move {
            let row: Option<(String, String, String)> = sqlx::query_as(
                "SELECT kind, data::text, status FROM blank_core.facts WHERE id = $1",
            )
            .bind(id)
            .fetch_optional(db.core())
            .await
            .context("read the fact")?;
            let Some((kind, data, status)) = row else {
                anyhow::bail!("there is no fact {id}");
            };
            if status == "prepared" {
                anyhow::bail!("fact {id} has already been handled");
            }

            let handled = crate::lists::read_only(&db, async |conn| {
                let has: bool = sqlx::query_scalar("SELECT blank.has_handler($1)")
                    .bind(&kind)
                    .fetch_one(&mut *conn)
                    .await
                    .context("check for a handler")?;
                if !has {
                    return Ok(HandleResult::NoHandler);
                }
                match sqlx::query_scalar::<_, String>(
                    "SELECT coalesce(jsonb_agg(CASE \
                                WHEN jsonb_typeof(h) <> 'object' THEN h \
                                WHEN h->>'at' IS NULL OR jsonb_typeof(h->'changes') <> 'array' \
                                    THEN h - 'stands' \
                                ELSE h || jsonb_build_object('stands', blank.rows_stand(h->'changes')) \
                            END), '[]'::jsonb)::text \
                       FROM blank.handle($1, $2::jsonb) AS h",
                )
                .bind(&kind)
                .bind(&data)
                .fetch_one(&mut *conn)
                .await
                {
                    Ok(prepared) => Ok(HandleResult::Prepared(prepared)),
                    Err(sqlx::Error::Database(database)) => Ok(HandleResult::Refused(
                        dry_run::refusal_message(database.as_ref()),
                    )),
                    Err(error) => Err(error).context("run the workspace's handler"),
                }
            })
            .await
            .context("handle the fact")?;

            match handled {
                HandleResult::NoHandler => {
                    let mut tx = db
                        .core()
                        .begin()
                        .await
                        .context("begin the unhandled fact transaction")?;
                    sqlx::query(
                        "UPDATE blank_core.facts SET status = 'unhandled', error = NULL WHERE id = $1 AND status <> 'prepared'",
                    )
                    .bind(id)
                    .execute(&mut *tx)
                    .await
                    .context("mark the fact unhandled")?;
                    audit::record(
                        &mut tx,
                        &actor,
                        "fact.unhandled",
                        &format!("fact:{id}"),
                        None,
                    )
                    .await?;
                    tx.commit()
                        .await
                        .context("commit the unhandled fact transaction")?;
                    Ok(FactOutcome::NoHandler)
                }
                HandleResult::Refused(reason) => {
                    record_fact_failure(&db, id, &actor, &reason).await?;
                    Ok(FactOutcome::Failed(reason))
                }
                HandleResult::Prepared(prepared) => {
                    let mut tx = db
                        .core()
                        .begin()
                        .await
                        .context("begin the prepared fact transaction")?;
                    let ids = match sqlx::query_scalar::<_, i64>(
                        "SELECT new_id FROM blank_core.fact_prepared($1, $2, $3, $4::jsonb) AS new_id",
                    )
                    .bind(id)
                    .bind(&actor)
                    .bind(db.person())
                    .bind(&prepared)
                    .fetch_all(&mut *tx)
                    .await
                    {
                        Ok(ids) => ids,
                        Err(sqlx::Error::Database(database)) => {
                            drop(tx);
                            let reason = dry_run::refusal_message(database.as_ref());
                            record_fact_failure(&db, id, &actor, &reason).await?;
                            return Ok(FactOutcome::Failed(reason));
                        }
                        Err(error) => {
                            return Err(error).context("store what the handler prepared");
                        }
                    };
                    audit::record(
                        &mut tx,
                        &actor,
                        "fact.prepared",
                        &format!("fact:{id}"),
                        None,
                    )
                    .await?;
                    tx.commit()
                        .await
                        .context("commit the prepared fact transaction")?;
                    Ok(FactOutcome::Prepared(ids))
                }
            }
        })
    }
}
