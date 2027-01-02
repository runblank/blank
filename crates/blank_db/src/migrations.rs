use crate::Database;
use crate::audit;
use crate::dry_run::{self, DryRun, ScriptOutcome};
use crate::sidebar;
use anyhow::Context;
use sqlx::PgConnection;
use sqlx::types::Json;

pub(crate) async fn apply_in_tx(
    conn: &mut PgConnection,
    id: i64,
    token: &str,
    up: &str,
    down: &str,
) -> anyhow::Result<Outcome> {
    let stood = sidebar::places(&mut *conn).await?;
    let mut report = dry_run::attempt(conn, up, down, None, None)
        .await
        .context("check the change before applying it")?;
    // A list that was moved since this was prepared is no reason to refuse it.
    let left = &mut report.left_after_undo;
    left.retain(|change| !sidebar::only_moved(change));
    if let Some(reason) = report.problem() {
        return Ok(Outcome::Failed(reason));
    }
    let known = sidebar::places(&mut *conn).await?;
    let settings_before = dry_run::role_settings(conn).await?;
    match dry_run::run_script(conn, up)
        .await
        .context("apply the up script")?
    {
        ScriptOutcome::Ran => {}
        ScriptOutcome::Refused(message) => {
            return Ok(Outcome::Failed(format!(
                "The change could not run: {message}"
            )));
        }
    }
    if dry_run::role_settings(conn).await? != settings_before {
        return Ok(Outcome::Failed(dry_run::ROLE_SETTINGS_PROBLEM.to_string()));
    }
    sidebar::keep_places(&mut *conn, &stood, &known).await?;
    sqlx::query("SELECT blank.migration_applied($1, $2::uuid)")
        .bind(id)
        .bind(token)
        .execute(&mut *conn)
        .await
        .context("record the applied migration")?;
    Ok(Outcome::Done)
}

pub(crate) async fn undo_in_tx(
    conn: &mut PgConnection,
    id: i64,
    token: &str,
    up: &str,
    down: &str,
) -> anyhow::Result<Outcome> {
    sqlx::query("SET LOCAL statement_timeout = '30s'")
        .execute(&mut *conn)
        .await
        .context("set the undo statement timeout")?;
    let stood = sidebar::places(&mut *conn).await?;
    let known = match dry_run::undo_loses(conn, up, down)
        .await
        .context("check the undo before applying it")?
    {
        Ok(known) => known,
        Err(reason) => return Ok(Outcome::Failed(reason)),
    };
    let settings_before = dry_run::role_settings(conn).await?;
    match dry_run::run_script(conn, down)
        .await
        .context("apply the down script")?
    {
        ScriptOutcome::Ran => {}
        ScriptOutcome::Refused(message) => return Ok(Outcome::Failed(message)),
    }
    if dry_run::role_settings(conn).await? != settings_before {
        return Ok(Outcome::Failed(dry_run::ROLE_SETTINGS_PROBLEM.to_string()));
    }
    sidebar::keep_places(&mut *conn, &stood, &known).await?;
    sqlx::query("SELECT blank.migration_undone($1, $2::uuid)")
        .bind(id)
        .bind(token)
        .execute(&mut *conn)
        .await
        .context("record the undone migration")?;
    Ok(Outcome::Done)
}

pub(crate) async fn record_undo_failure(
    db: &Database,
    id: i64,
    actor: &str,
    message: &str,
) -> anyhow::Result<()> {
    let mut tx = db
        .core()
        .begin()
        .await
        .context("begin the undo failure transaction")?;
    sqlx::query(
        "UPDATE blank_core.migrations SET error = $2, token = NULL, token_actor = NULL WHERE id = $1",
    )
    .bind(id)
    .bind(message)
    .execute(&mut *tx)
    .await
    .context("record the failed undo")?;
    audit::record(
        &mut tx,
        actor,
        "migration.undo_failed",
        &format!("migration:{id}"),
        Some(message),
    )
    .await?;
    tx.commit()
        .await
        .context("commit the undo failure transaction")?;
    Ok(())
}

pub(crate) async fn record_apply_failure(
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
        "UPDATE blank_core.migrations SET status = 'failed', error = $2, decided_at = now(), token = NULL, token_actor = NULL WHERE id = $1 AND status = 'proposed'",
    )
    .bind(id)
    .bind(reason)
    .execute(&mut *tx)
    .await
    .context("record the failed migration")?;
    audit::record(
        &mut tx,
        actor,
        "migration.failed",
        &format!("migration:{id}"),
        Some(reason),
    )
    .await?;
    tx.commit()
        .await
        .context("commit the failure transaction")?;
    Ok(())
}

/// True when a proposal on Today points at this migration.
async fn decided_on_today(db: &Database, id: i64) -> anyhow::Result<bool> {
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM blank_core.proposals WHERE migration_id = $1 AND person = $2)",
    )
    .bind(id)
    .bind(db.person())
    .fetch_one(db.core())
    .await
    .context("check whether the migration has a row on Today")?;
    Ok(exists)
}

type MigrationRow = (
    i64,
    String,
    String,
    String,
    String,
    Json<DryRun>,
    Option<String>,
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MigrationStatus {
    Proposed,
    Applied,
    Undone,
    Rejected,
    Failed,
}

impl MigrationStatus {
    fn from_db(text: &str) -> anyhow::Result<Self> {
        match text {
            "proposed" => Ok(Self::Proposed),
            "applied" => Ok(Self::Applied),
            "undone" => Ok(Self::Undone),
            "rejected" => Ok(Self::Rejected),
            "failed" => Ok(Self::Failed),
            other => anyhow::bail!("unknown migration status: {other}"),
        }
    }
}

/// A change to the org schema that an AI proposed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Migration {
    pub id: i64,
    /// One plain sentence that says what the change does.
    pub title: String,
    pub up_sql: String,
    pub down_sql: String,
    pub status: MigrationStatus,
    /// The dry run made when it was proposed.
    pub preview: DryRun,
    /// Why applying or undoing it failed, if it did.
    pub error: Option<String>,
}

/// What became of a proposal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MigrationProposal {
    /// Stored and waiting for a person to approve it.
    Recorded(Migration),
    /// Not stored: a script failed, or undoing would not put everything back. The report says which.
    Refused(DryRun),
}

/// How applying or undoing went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// The database refused. Nothing was changed, and the reason is stored on the record.
    Failed(String),
}

/// Checks a change, its row changes and its example rows, if any, and stores the change
/// waiting for approval.
async fn propose_migration_work(
    db: &Database,
    actor: String,
    title: String,
    up: String,
    down: String,
    rows: Option<String>,
    examples: Option<String>,
) -> anyhow::Result<MigrationProposal> {
    let title = title.trim().to_string();
    if title.is_empty() {
        anyhow::bail!("the title is empty");
    }
    let up = up.trim().to_string();
    let down = down.trim().to_string();
    let report =
        dry_run::check_with_examples(db, &up, &down, rows.as_deref(), examples.as_deref()).await?;
    if report.problem().is_some() {
        return Ok(MigrationProposal::Refused(report));
    }

    let mut tx = db
        .core()
        .begin()
        .await
        .context("begin the proposal transaction")?;
    let (id,): (i64,) = sqlx::query_as(
        "INSERT INTO blank_core.migrations (title, up_sql, down_sql, preview) VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(&title)
    .bind(&up)
    .bind(&down)
    .bind(Json(&report))
    .fetch_one(&mut *tx)
    .await
    .context("insert the migration")?;
    audit::record(
        &mut tx,
        &actor,
        "migration.proposed",
        &format!("migration:{id}"),
        Some(&title),
    )
    .await?;
    tx.commit()
        .await
        .context("commit the proposal transaction")?;
    Ok(MigrationProposal::Recorded(Migration {
        id,
        title,
        up_sql: up,
        down_sql: down,
        status: MigrationStatus::Proposed,
        preview: report,
        error: None,
    }))
}

impl Database {
    pub fn apply_migration(
        &self,
        id: i64,
        actor: impl Into<String>,
    ) -> impl Future<Output = anyhow::Result<Outcome>> + Send + 'static {
        let actor = actor.into();
        let db = self.clone();
        self.run(async move {
            let _guard = db.inner.org_writes.lock().await;
            if decided_on_today(&db, id).await? {
                anyhow::bail!("migration {id} is decided on Today");
            }
            let key: Option<(String, String, String)> = sqlx::query_as(
                "UPDATE blank_core.migrations SET token = gen_random_uuid(), token_actor = $2 WHERE id = $1 AND status = 'proposed' RETURNING token::text, up_sql, down_sql",
            )
            .bind(id)
            .bind(&actor)
            .fetch_optional(db.core())
            .await
            .context("issue the apply key")?;
            let Some((token, up, down)) = key else {
                anyhow::bail!("migration {id} is not waiting for approval");
            };

            let mut conn = db.org().acquire().await.context("take an org connection")?;
            let result: anyhow::Result<Outcome> = async {
                let mut tx = sqlx::Connection::begin(&mut *conn)
                    .await
                    .context("begin the apply transaction")?;
                sqlx::query(
                    "SELECT set_config('role', 'org', true) \
                     WHERE pg_has_role(session_user, 'org', 'SET')",
                )
                .execute(&mut *tx)
                .await
                .context("switch to org for the apply")?;
                match apply_in_tx(&mut tx, id, &token, &up, &down).await {
                    Ok(Outcome::Done) => {
                        tx.commit().await.context("commit the apply transaction")?;
                        Ok(Outcome::Done)
                    }
                    Ok(Outcome::Failed(reason)) => {
                        tx.rollback()
                            .await
                            .context("roll back the apply transaction")?;
                        Ok(Outcome::Failed(reason))
                    }
                    Err(error) => {
                        let _ = tx.rollback().await;
                        Err(error)
                    }
                }
            }
            .await;
            crate::close_quietly(conn).await;
            let outcome = result?;
            if let Outcome::Failed(reason) = &outcome {
                record_apply_failure(&db, id, &actor, reason).await?;
            }
            Ok(outcome)
        })
    }

    /// Undoes the most recent applied change.
    ///
    /// Undoing is refused, and nothing is changed, when it would lose rows that were
    /// added or changed since the change was applied.
    pub fn undo_migration(
        &self,
        id: i64,
        actor: impl Into<String>,
    ) -> impl Future<Output = anyhow::Result<Outcome>> + Send + 'static {
        let actor = actor.into();
        let db = self.clone();
        self.run(async move {
            let _guard = db.inner.org_writes.lock().await;
            if decided_on_today(&db, id).await? {
                anyhow::bail!("migration {id} is decided on Today");
            }
            let key: Option<(String, String, String)> = sqlx::query_as(
                "UPDATE blank_core.migrations m SET token = gen_random_uuid(), token_actor = $2 WHERE m.id = $1 AND m.status = 'applied' AND m.apply_order = (SELECT max(apply_order) FROM blank_core.migrations WHERE status = 'applied') RETURNING token::text, up_sql, down_sql",
            )
            .bind(id)
            .bind(&actor)
            .fetch_optional(db.core())
            .await
            .context("issue the undo key")?;
            let Some((token, up, down)) = key else {
                anyhow::bail!("migration {id} is not the most recent applied change");
            };

            let mut conn = db.org().acquire().await.context("take an org connection")?;
            let result: anyhow::Result<Outcome> = async {
                let mut tx = sqlx::Connection::begin(&mut *conn)
                    .await
                    .context("begin the undo transaction")?;
                sqlx::query(
                    "SELECT set_config('role', 'org', true) \
                     WHERE pg_has_role(session_user, 'org', 'SET')",
                )
                .execute(&mut *tx)
                .await
                .context("switch to org for the undo")?;
                match undo_in_tx(&mut tx, id, &token, &up, &down).await {
                    Ok(Outcome::Done) => {
                        tx.commit().await.context("commit the undo transaction")?;
                        Ok(Outcome::Done)
                    }
                    Ok(Outcome::Failed(message)) => {
                        tx.rollback()
                            .await
                            .context("roll back the undo transaction")?;
                        Ok(Outcome::Failed(message))
                    }
                    Err(error) => {
                        let _ = tx.rollback().await;
                        Err(error)
                    }
                }
            }
            .await;
            crate::close_quietly(conn).await;
            let outcome = result?;
            if let Outcome::Failed(message) = &outcome {
                record_undo_failure(&db, id, &actor, message).await?;
            }
            Ok(outcome)
        })
    }

    pub fn propose_migration(
        &self,
        actor: impl Into<String>,
        title: impl Into<String>,
        up: impl Into<String>,
        down: impl Into<String>,
    ) -> impl Future<Output = anyhow::Result<MigrationProposal>> + Send + 'static {
        let actor = actor.into();
        let title = title.into();
        let up = up.into();
        let down = down.into();
        let db = self.clone();
        self.run(
            async move { propose_migration_work(&db, actor, title, up, down, None, None).await },
        )
    }

    /// Stores a change to the workspace's structure together with the row changes that go
    /// with it, if its trial and theirs pass. Returns why they cannot be used otherwise.
    pub fn propose_migration_with_rows(
        &self,
        actor: impl Into<String>,
        title: impl Into<String>,
        up: impl Into<String>,
        down: impl Into<String>,
        rows: impl Into<String>,
    ) -> impl Future<Output = anyhow::Result<MigrationProposal>> + Send + 'static {
        let actor = actor.into();
        let title = title.into();
        let up = up.into();
        let down = down.into();
        let rows = rows.into();
        let db = self.clone();
        self.run(async move {
            propose_migration_work(&db, actor, title, up, down, Some(rows), None).await
        })
    }

    /// Stores a change to the workspace's structure together with the row changes and
    /// example rows that go with it, when either is given, if their trials pass. Example
    /// rows are kept with the change and never applied when it is approved. Returns why
    /// they cannot be used otherwise.
    pub fn propose_migration_with_rows_and_examples(
        &self,
        actor: impl Into<String>,
        title: impl Into<String>,
        up: impl Into<String>,
        down: impl Into<String>,
        rows: Option<String>,
        examples: Option<String>,
    ) -> impl Future<Output = anyhow::Result<MigrationProposal>> + Send + 'static {
        let actor = actor.into();
        let title = title.into();
        let up = up.into();
        let down = down.into();
        let db = self.clone();
        self.run(async move {
            propose_migration_work(&db, actor, title, up, down, rows, examples).await
        })
    }

    pub fn reject_migration(
        &self,
        id: i64,
        actor: impl Into<String>,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let actor = actor.into();
        let db = self.clone();
        self.run(async move {
            if decided_on_today(&db, id).await? {
                anyhow::bail!("migration {id} is decided on Today");
            }
            let mut tx = db
                .core()
                .begin()
                .await
                .context("begin the rejection transaction")?;
            let result = sqlx::query(
                "UPDATE blank_core.migrations SET status = 'rejected', decided_at = now() WHERE id = $1 AND status = 'proposed'",
            )
            .bind(id)
            .execute(&mut *tx)
            .await
            .context("reject the migration")?;
            if result.rows_affected() == 0 {
                anyhow::bail!("migration {id} is not waiting for approval");
            }
            audit::record(
                &mut tx,
                &actor,
                "migration.rejected",
                &format!("migration:{id}"),
                None,
            )
            .await?;
            tx.commit()
                .await
                .context("commit the rejection transaction")?;
            Ok(())
        })
    }

    /// Every migration, newest first.
    pub fn migrations(
        &self,
    ) -> impl Future<Output = anyhow::Result<Vec<Migration>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let rows: Vec<MigrationRow> = sqlx::query_as(
                "SELECT id, title, up_sql, down_sql, status, preview, error FROM blank_core.migrations ORDER BY id DESC",
            )
            .fetch_all(db.core())
            .await
            .context("read the migrations")?;
            rows.into_iter()
                .map(|(id, title, up_sql, down_sql, status, preview, error)| {
                    Ok(Migration {
                        id,
                        title,
                        up_sql,
                        down_sql,
                        status: MigrationStatus::from_db(&status)?,
                        preview: preview.0,
                        error,
                    })
                })
                .collect()
        })
    }
}
