use crate::Database;
use crate::audit;
use crate::dry_run;
use crate::lists::read_only;
use crate::migrations::Outcome;
use crate::scheduled::{self, ActionTime, STOPPED, Stop};
use crate::sheets::sheet_kinds;
use anyhow::Context;
use blank_core::{ItemState, Moment, TodayItem, WHOLE_REASON_PREFIX};
use sqlx::PgConnection;

/// Where a proposal stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProposalStatus {
    Waiting,
    Held,
    /// Approved, and waiting for its time or running.
    Scheduled,
    Approved,
    Failed,
    Withdrawn,
}

impl ProposalStatus {
    pub(crate) fn from_db(text: &str) -> anyhow::Result<Self> {
        match text {
            "waiting" => Ok(Self::Waiting),
            "held" => Ok(Self::Held),
            "scheduled" => Ok(Self::Scheduled),
            "approved" => Ok(Self::Approved),
            "failed" => Ok(Self::Failed),
            "withdrawn" => Ok(Self::Withdrawn),
            other => anyhow::bail!("unknown proposal status: {other}"),
        }
    }
}

/// A waiting structure change, with what the setup preview needs to show and apply it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitingSetup {
    /// The row's id on Today.
    pub id: i64,
    /// The change's title.
    pub title: String,
    /// The script that makes the change.
    pub up: String,
    /// The script that undoes it.
    pub down: String,
    /// The row changes that go with the change, as JSON text, when it has any.
    pub rows: Option<String>,
    /// The example rows kept with the row, as JSON text, when it has any.
    pub examples: Option<String>,
}

/// Something prepared for a person to approve.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proposal {
    pub id: i64,
    pub status: ProposalStatus,
    /// What the row says, as JSON text (an object). The database never looks inside.
    pub card: String,
    /// The row changes approving makes, as JSON text (a list, see `sql/0008_apply_changes.sql`).
    pub changes: String,
    /// The example rows kept with the structure change, as JSON text (a list; empty when
    /// none). They are never applied on approval.
    pub examples: String,
    /// Why approving or undoing it failed, if it did.
    pub error: Option<String>,
    /// The structure change this row stands for, if it stands for one.
    pub migration: Option<i64>,
    /// When it should run, in seconds since 1970. `None`: as soon as it is approved.
    pub at: Option<i64>,
}

type TodayDbRow = (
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
    bool,
    Option<i64>,
    bool,
);

/// The structure change a row stands for, with the one-time key that records it.
struct Rule {
    id: i64,
    token: String,
    up: String,
    down: String,
}

/// Why applying or taking back a row stopped, with the words kept for Today beside the
/// exact technical reason.
struct StepFailure {
    /// The exact reason callers and the audit log are given.
    technical: String,
    /// The reason the proposal row keeps for Today.
    for_person: String,
    /// How the failure is told apart for a log line.
    kind: dry_run::RefusalKind,
    /// Whether trying again can help.
    again: bool,
}

impl StepFailure {
    /// Builds the failure from a database refusal of the row changes.
    fn from_database(database: &(dyn sqlx::error::DatabaseError + 'static)) -> Self {
        let refusal = dry_run::refusal(database);
        Self {
            technical: refusal.technical,
            for_person: refusal.for_person,
            kind: refusal.kind,
            again: false,
        }
    }

    /// Builds the failure from a reason that is already Blank's own words.
    fn plain(reason: String) -> Self {
        Self {
            for_person: reason.clone(),
            technical: reason,
            kind: dry_run::RefusalKind::Other,
            again: false,
        }
    }

    /// The person stopped it before it was over.
    fn stopped() -> Self {
        Self {
            for_person: format!("{WHOLE_REASON_PREFIX}{STOPPED}"),
            again: true,
            ..Self::plain(STOPPED.to_string())
        }
    }
}

/// What trying to apply or take back a proposal's changes did.
enum StepOutcome {
    /// The change ran and was recorded.
    Done,
    /// The database refused, and nothing was kept.
    Failed(StepFailure),
}

type ProposalDbRow = (
    i64,
    String,
    String,
    String,
    String,
    Option<String>,
    Option<i64>,
    Option<i64>,
);

type WaitingSetupRow = (i64, String, String, String, Option<String>, Option<String>);

/// What a decision about a Today row did, and whose login's windows should read again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecisionOutcome {
    pub outcome: Outcome,
    pub tell: Vec<String>,
}

impl DecisionOutcome {
    pub(crate) fn done(tell: Vec<String>) -> Self {
        Self {
            outcome: Outcome::Done,
            tell,
        }
    }

    pub(crate) fn failed(reason: String, tell: Vec<String>) -> Self {
        Self {
            outcome: Outcome::Failed(reason),
            tell,
        }
    }
}

/// A proposal to store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewProposal {
    pub card: String,
    pub changes: String,
    /// A held proposal is shown but cannot be approved.
    pub held: bool,
    /// When it should run. `None`: as soon as it is approved.
    pub time: Option<ActionTime>,
    /// The edit to a file it stands for, as JSON text (an object). It needs a time.
    pub file: Option<String>,
}

/// Whether the proposal with this id was withdrawn.
async fn is_withdrawn(db: &Database, id: i64) -> anyhow::Result<bool> {
    let status: Option<String> =
        sqlx::query_scalar("SELECT status FROM blank_core.proposals WHERE id = $1 AND person = $2")
            .bind(id)
            .bind(db.person())
            .fetch_optional(db.core())
            .await
            .context("read the proposal's status")?;
    Ok(status.as_deref() == Some("withdrawn"))
}

async fn approve_in_tx(
    conn: &mut PgConnection,
    id: i64,
    token: &str,
    changes: &str,
    stands: &str,
    rule: Option<&Rule>,
) -> anyhow::Result<StepOutcome> {
    sqlx::query("SET LOCAL statement_timeout = '30s'")
        .execute(&mut *conn)
        .await
        .context("set the approve statement timeout")?;
    match sqlx::query("SELECT blank.rows_still_stand($1::jsonb)")
        .bind(stands)
        .execute(&mut *conn)
        .await
    {
        Ok(_) => {}
        Err(sqlx::Error::Database(database)) => {
            return Ok(StepOutcome::Failed(StepFailure::from_database(
                database.as_ref(),
            )));
        }
        Err(error) => return Err(error).context("look whether the rows still stand"),
    }
    if let Some(rule) = rule {
        match crate::migrations::apply_in_tx(conn, rule.id, &rule.token, &rule.up, &rule.down)
            .await?
        {
            Outcome::Done => {}
            Outcome::Failed(reason) => {
                return Ok(StepOutcome::Failed(StepFailure::plain(reason)));
            }
        }
    }
    let undo_list: String = match sqlx::query_scalar("SELECT blank.apply_changes($1::jsonb)::text")
        .bind(changes)
        .fetch_one(&mut *conn)
        .await
    {
        Ok(undo_list) => undo_list,
        Err(sqlx::Error::Database(database)) => {
            return Ok(StepOutcome::Failed(StepFailure::from_database(
                database.as_ref(),
            )));
        }
        Err(error) => return Err(error).context("apply the proposal's changes"),
    };
    sqlx::query("SELECT blank.proposal_approved($1, $2::uuid, $3::jsonb)")
        .bind(id)
        .bind(token)
        .bind(&undo_list)
        .execute(&mut *conn)
        .await
        .context("record the approved proposal")?;
    Ok(StepOutcome::Done)
}

async fn record_approve_failure(
    db: &Database,
    id: i64,
    actor: &str,
    failure: &StepFailure,
) -> anyhow::Result<()> {
    tracing::warn!(
        kind = failure.kind.as_str(),
        id,
        "a proposal could not be approved"
    );
    let mut tx = db
        .core()
        .begin()
        .await
        .context("begin the failure transaction")?;
    sqlx::query(
        "UPDATE blank_core.proposals SET status = 'failed', error = $2, again = $3, decided_at = CASE WHEN run_at IS NULL THEN now() ELSE date_trunc('second', now()) END, token = NULL, token_actor = NULL WHERE id = $1 AND status IN ('waiting', 'scheduled')",
    )
    .bind(id)
    .bind(&failure.for_person)
    .bind(failure.again)
    .execute(&mut *tx)
    .await
    .context("record the failed proposal")?;
    audit::record(
        &mut tx,
        actor,
        "proposal.failed",
        &format!("proposal:{id}"),
        Some(&failure.technical),
    )
    .await?;
    tx.commit()
        .await
        .context("commit the failure transaction")?;
    Ok(())
}

/// A row whose changes may be made now, with the one-time key that records them.
pub(crate) struct Agreed {
    pub id: i64,
    pub actor: String,
    pub token: String,
    /// The row changes, as JSON text (a list).
    pub changes: String,
    /// What the rows they touch must still hold, as JSON text (a list).
    pub stands: String,
    pub migration: Option<i64>,
}

/// Makes the changes of a row and marks it approved, in one transaction, or keeps why not.
/// The caller holds the lock for writes. What is asked to stop before it is over leaves
/// everything as it was.
pub(crate) async fn carry_out(
    db: &Database,
    agreed: &Agreed,
    stop: Option<Stop>,
) -> anyhow::Result<DecisionOutcome> {
    let (id, actor) = (agreed.id, agreed.actor.as_str());
    let person = db.person().to_string();
    let rule: Option<Rule> = match agreed.migration {
        Some(migration_id) => {
            let row: Option<(String, String, String)> = sqlx::query_as(
                "UPDATE blank_core.migrations SET token = gen_random_uuid(), token_actor = $2 WHERE id = $1 AND status IN ('proposed', 'undone') RETURNING token::text, up_sql, down_sql",
            )
            .bind(migration_id)
            .bind(actor)
            .fetch_optional(db.core())
            .await
            .context("issue the migration's approve key")?;
            match row {
                Some((token, up, down)) => Some(Rule {
                    id: migration_id,
                    token,
                    up,
                    down,
                }),
                None => {
                    let reason = "The change this row stands for is no longer waiting.".to_string();
                    let failure = StepFailure::plain(reason.clone());
                    record_approve_failure(db, id, actor, &failure).await?;
                    return Ok(DecisionOutcome::failed(reason, vec![person]));
                }
            }
        }
        None => None,
    };

    let mut conn = db.org().acquire().await.context("take an org connection")?;
    let process: i32 = sqlx::query_scalar("SELECT pg_catalog.pg_backend_pid()")
        .fetch_one(&mut *conn)
        .await
        .context("read which connection carries a row out")?;
    let result: anyhow::Result<StepOutcome> = async {
        let mut tx = sqlx::Connection::begin(&mut *conn)
            .await
            .context("begin the approve transaction")?;
        if rule.is_some() {
            sqlx::query(
                "SELECT set_config('role', 'org', true) \
                 WHERE pg_has_role(session_user, 'org', 'SET')",
            )
            .execute(&mut *tx)
            .await
            .context("switch to org for the structure work")?;
        }
        let steps = approve_in_tx(
            &mut tx,
            id,
            &agreed.token,
            &agreed.changes,
            &agreed.stands,
            rule.as_ref(),
        );
        let steps = tokio::select! {
            steps = steps => steps,
            () = scheduled::asked_to_stop(stop) => {
                // Once its connection is gone, so is everything it did.
                sqlx::query("SELECT pg_catalog.pg_terminate_backend($1, 10000)")
                    .bind(process)
                    .execute(&db.inner.admin)
                    .await
                    .context("stop the approve transaction")?;
                return Ok(StepOutcome::Failed(StepFailure::stopped()));
            }
        };
        match steps {
            Ok(StepOutcome::Done) => {
                tx.commit()
                    .await
                    .context("commit the approve transaction")?;
                Ok(StepOutcome::Done)
            }
            Ok(StepOutcome::Failed(failure)) => {
                tx.rollback()
                    .await
                    .context("roll back the approve transaction")?;
                Ok(StepOutcome::Failed(failure))
            }
            Err(error) => {
                let _ = tx.rollback().await;
                Err(error)
            }
        }
    }
    .await;
    crate::close_quietly(conn).await;
    match result? {
        StepOutcome::Done => Ok(DecisionOutcome::done(vec![person])),
        StepOutcome::Failed(failure) => {
            record_approve_failure(db, id, actor, &failure).await?;
            if let Some(rule) = &rule {
                crate::migrations::record_apply_failure(db, rule.id, actor, &failure.technical)
                    .await?;
            }
            Ok(DecisionOutcome::failed(failure.technical, vec![person]))
        }
    }
}

async fn undo_in_tx(
    conn: &mut PgConnection,
    id: i64,
    token: &str,
    undo: &str,
    rule: Option<&Rule>,
) -> anyhow::Result<StepOutcome> {
    sqlx::query("SET LOCAL statement_timeout = '30s'")
        .execute(&mut *conn)
        .await
        .context("set the undo statement timeout")?;
    match sqlx::query("SELECT blank.apply_changes($1::jsonb)")
        .bind(undo)
        .execute(&mut *conn)
        .await
    {
        Ok(_) => {}
        Err(sqlx::Error::Database(database)) => {
            return Ok(StepOutcome::Failed(StepFailure::from_database(
                database.as_ref(),
            )));
        }
        Err(error) => return Err(error).context("take the proposal's changes back"),
    }
    if let Some(rule) = rule {
        match crate::migrations::undo_in_tx(conn, rule.id, &rule.token, &rule.up, &rule.down)
            .await?
        {
            Outcome::Done => {}
            Outcome::Failed(message) => {
                return Ok(StepOutcome::Failed(StepFailure::plain(message)));
            }
        }
    }
    sqlx::query("SELECT blank.proposal_undone($1, $2::uuid)")
        .bind(id)
        .bind(token)
        .execute(&mut *conn)
        .await
        .context("record the undone proposal")?;
    Ok(StepOutcome::Done)
}

async fn record_undo_failure(
    db: &Database,
    id: i64,
    actor: &str,
    reason: &str,
    shown: &str,
    kind: dry_run::RefusalKind,
) -> anyhow::Result<()> {
    tracing::warn!(
        kind = kind.as_str(),
        id,
        "a proposal could not be taken back"
    );
    let mut tx = db
        .core()
        .begin()
        .await
        .context("begin the undo failure transaction")?;
    sqlx::query(
        "UPDATE blank_core.proposals SET error = $2, token = NULL, token_actor = NULL WHERE id = $1",
    )
    .bind(id)
    .bind(shown)
    .execute(&mut *tx)
    .await
    .context("record the failed undo")?;
    audit::record(
        &mut tx,
        actor,
        "proposal.undo_failed",
        &format!("proposal:{id}"),
        Some(reason),
    )
    .await?;
    tx.commit()
        .await
        .context("commit the undo failure transaction")?;
    Ok(())
}

/// Stores a proposed structure change on Today as a row, with the row changes and example
/// rows that go with it as JSON text.
async fn add_rule_work(
    db: &Database,
    actor: String,
    migration_id: i64,
    card: String,
    changes: String,
    examples: String,
    time: Option<ActionTime>,
) -> anyhow::Result<Proposal> {
    let stands = scheduled::stands(db, time, &changes).await?;
    let mut tx = db
        .core()
        .begin()
        .await
        .context("begin the rule transaction")?;
    let status: Option<String> =
        sqlx::query_scalar("SELECT status FROM blank_core.migrations WHERE id = $1 FOR UPDATE")
            .bind(migration_id)
            .fetch_optional(&mut *tx)
            .await
            .context("read the migration's status")?;
    if status.as_deref() != Some("proposed") {
        anyhow::bail!("migration {migration_id} is not waiting for approval");
    }
    let taken: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM blank_core.proposals WHERE migration_id = $1)",
    )
    .bind(migration_id)
    .fetch_one(&mut *tx)
    .await
    .context("check for an existing row")?;
    if taken {
        anyhow::bail!("migration {migration_id} already has a row on Today");
    }
    let (id, status, card, changes, examples, error, migration, at): ProposalDbRow = sqlx::query_as(
        "INSERT INTO blank_core.proposals (card, changes, examples, status, migration_id, person, run_at, turn_id, stands) VALUES ($1::jsonb, $2::jsonb, $3::jsonb, 'waiting', $4, $5, to_timestamp($6), $7, $8::jsonb) RETURNING id, status, card::text, changes::text, examples::text, error, migration_id, floor(extract(epoch FROM run_at))::bigint",
    )
    .bind(&card)
    .bind(&changes)
    .bind(&examples)
    .bind(migration_id)
    .bind(db.person())
    .bind(time.map(|time| time.at as f64))
    .bind(time.and_then(|time| time.turn))
    .bind(&stands)
    .fetch_one(&mut *tx)
    .await
    .context("store the rule")?;
    audit::record(
        &mut tx,
        &actor,
        "proposal.added",
        &format!("proposal:{id}"),
        Some(&format!("migration:{migration_id}")),
    )
    .await?;
    tx.commit().await.context("commit the rule transaction")?;
    Ok(Proposal {
        id,
        status: ProposalStatus::from_db(&status)?,
        card,
        changes,
        examples,
        error,
        migration,
        at,
    })
}

impl Database {
    /// Stores a proposal. `actor` is who prepared it.
    pub fn add_proposal(
        &self,
        actor: impl Into<String>,
        proposal: NewProposal,
    ) -> impl Future<Output = anyhow::Result<Proposal>> + Send + 'static {
        let actor = actor.into();
        let db = self.clone();
        self.run(async move {
            let status = if proposal.held { "held" } else { "waiting" };
            let time = proposal.time;
            let stands = scheduled::stands(&db, time, &proposal.changes).await?;
            let mut tx = db
                .core()
                .begin()
                .await
                .context("begin the proposal transaction")?;
            let (id, status, card, changes, examples, error, migration, at): ProposalDbRow =
                sqlx::query_as(
                    "INSERT INTO blank_core.proposals (card, changes, status, person, run_at, turn_id, stands, file) VALUES ($1::jsonb, $2::jsonb, $3, $4, to_timestamp($5), $6, $7::jsonb, $8::jsonb) RETURNING id, status, card::text, changes::text, examples::text, error, migration_id, floor(extract(epoch FROM run_at))::bigint",
                )
                .bind(&proposal.card)
                .bind(&proposal.changes)
                .bind(status)
                .bind(db.person())
                .bind(time.map(|time| time.at as f64))
                .bind(time.and_then(|time| time.turn))
                .bind(&stands)
                .bind(&proposal.file)
                .fetch_one(&mut *tx)
                .await
                .context("store the proposal")?;
            audit::record(
                &mut tx,
                &actor,
                "proposal.added",
                &format!("proposal:{id}"),
                None,
            )
            .await?;
            tx.commit()
                .await
                .context("commit the proposal transaction")?;
            Ok(Proposal {
                id,
                status: ProposalStatus::from_db(&status)?,
                card,
                changes,
                examples,
                error,
                migration,
                at,
            })
        })
    }

    /// Shows a proposed structure change on Today as a row. `card` is what the row says,
    /// as JSON text (an object). Approving the row applies the change, and undoing the
    /// row undoes it.
    pub fn add_rule(
        &self,
        actor: impl Into<String>,
        migration_id: i64,
        card: impl Into<String>,
    ) -> impl Future<Output = anyhow::Result<Proposal>> + Send + 'static {
        let actor = actor.into();
        let card = card.into();
        let db = self.clone();
        self.run(async move {
            add_rule_work(
                &db,
                actor,
                migration_id,
                card,
                "[]".to_string(),
                "[]".to_string(),
                None,
            )
            .await
        })
    }

    /// Shows a proposed structure change on Today as a row, with the row changes that go
    /// with it. `card` is what the row says, as JSON text (an object), and `rows` is the
    /// list of row changes as JSON text. Approving the row applies the change and then
    /// the row changes; undoing the row takes the row changes back and then the change.
    pub fn add_rule_with_rows(
        &self,
        actor: impl Into<String>,
        migration_id: i64,
        card: impl Into<String>,
        rows: impl Into<String>,
    ) -> impl Future<Output = anyhow::Result<Proposal>> + Send + 'static {
        let actor = actor.into();
        let card = card.into();
        let rows = rows.into();
        let db = self.clone();
        self.run(async move {
            add_rule_work(&db, actor, migration_id, card, rows, "[]".to_string(), None).await
        })
    }

    /// Shows a proposed structure change on Today as a row, with the row changes and
    /// example rows that go with it, when either is given. Example rows are kept for the
    /// setup preview and are never applied when the row is approved. With a time the change
    /// waits for it once it is approved.
    pub fn add_rule_with_rows_and_examples(
        &self,
        actor: impl Into<String>,
        migration_id: i64,
        card: impl Into<String>,
        rows: Option<String>,
        examples: Option<String>,
        time: Option<ActionTime>,
    ) -> impl Future<Output = anyhow::Result<Proposal>> + Send + 'static {
        let actor = actor.into();
        let card = card.into();
        let rows = rows.unwrap_or_else(|| "[]".to_string());
        let examples = examples.unwrap_or_else(|| "[]".to_string());
        let db = self.clone();
        self.run(async move {
            add_rule_work(&db, actor, migration_id, card, rows, examples, time).await
        })
    }

    /// Tries a list of row changes the way approving would apply them, and keeps none.
    /// `None` when they can be applied as the workspace stands, otherwise why they cannot.
    pub fn try_rows(
        &self,
        changes: impl Into<String>,
    ) -> impl Future<Output = anyhow::Result<Option<String>>> + Send + 'static {
        let changes = changes.into();
        let db = self.clone();
        self.run(async move {
            let login = db.person().to_string();
            try_rows_for(&db, &login, &changes).await
        })
    }

    /// Every proposal, newest first.
    pub fn proposals(
        &self,
    ) -> impl Future<Output = anyhow::Result<Vec<Proposal>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let rows: Vec<ProposalDbRow> = sqlx::query_as(
                "SELECT id, status, card::text, changes::text, examples::text, error, migration_id, floor(extract(epoch FROM run_at))::bigint FROM blank_core.proposals WHERE person = $1 ORDER BY id DESC",
            )
            .bind(db.person())
            .fetch_all(db.core())
            .await
            .context("read the proposals")?;
            rows.into_iter()
                .map(|(id, status, card, changes, examples, error, migration, at)| {
                    Ok(Proposal {
                        id,
                        status: ProposalStatus::from_db(&status)?,
                        card,
                        changes,
                        examples,
                        error,
                        migration,
                        at,
                    })
                })
                .collect()
        })
    }

    /// The proposal with this id for the person the database is open as, if it is there.
    pub fn proposal(
        &self,
        id: i64,
    ) -> impl Future<Output = anyhow::Result<Option<Proposal>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let row: Option<ProposalDbRow> = sqlx::query_as(
                "SELECT id, status, card::text, changes::text, examples::text, error, migration_id, floor(extract(epoch FROM run_at))::bigint FROM blank_core.proposals WHERE id = $1 AND person = $2",
            )
            .bind(id)
            .bind(db.person())
            .fetch_optional(db.core())
            .await
            .context("read the proposal")?;
            match row {
                Some((id, status, card, changes, examples, error, migration, at)) => Ok(Some(Proposal {
                    id,
                    status: ProposalStatus::from_db(&status)?,
                    card,
                    changes,
                    examples,
                    error,
                    migration,
                    at,
                })),
                None => Ok(None),
            }
        })
    }

    /// What Today shows: every proposal that is still open, and those decided today.
    /// Open ones come first, newest first, then approved ones, most recently approved first,
    /// at most twenty of those. Withdrawn ones are never shown. One with a time stays when it
    /// couldn't be done, and is left out when it ran by itself.
    pub fn today(&self) -> impl Future<Output = anyhow::Result<Vec<TodayItem>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let rows: Vec<TodayDbRow> = sqlx::query_as(
                "SELECT id, status, card::text, \
                 to_char(created_at, 'FMHH12:MI am'), to_char(created_at, 'Mon FMDD'), \
                 created_at::date = current_date, floor(extract(epoch FROM now() - created_at))::bigint, \
                 to_char(decided_at, 'FMHH12:MI am'), to_char(decided_at, 'Mon FMDD'), \
                 decided_at::date = current_date, floor(extract(epoch FROM now() - decided_at))::bigint, \
                 error, (extract(epoch FROM decided_at) * 1000000)::bigint, \
                 function IS NOT NULL AND function->'undo' IS NULL, \
                 floor(extract(epoch FROM run_at))::bigint, again \
                 FROM blank_core.proposals \
                 WHERE person = $1 AND (status IN ('waiting', 'held') OR (status = 'failed' AND run_at IS NOT NULL) \
                       OR (status IN ('approved', 'failed') AND decided_at >= current_date AND (run_at IS NULL OR agreed_at >= run_at))) \
                 ORDER BY (status = 'approved'), CASE WHEN status = 'approved' THEN decided_at END DESC, id DESC",
            )
            .bind(db.person())
            .fetch_all(db.core())
            .await
            .context("read what Today shows")?;
            let mut ranked: Vec<(TodayItem, bool, Option<i64>, i64)> = Vec::new();
            for (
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
                for_good,
                at,
                again,
            ) in rows
            {
                let state = match ProposalStatus::from_db(&status)? {
                    ProposalStatus::Withdrawn | ProposalStatus::Scheduled => continue,
                    ProposalStatus::Waiting => ItemState::Waiting,
                    ProposalStatus::Held => ItemState::Held,
                    ProposalStatus::Approved => ItemState::Approved,
                    ProposalStatus::Failed => ItemState::Failed,
                };
                let decided = match (decided_clock, decided_day, decided_today, decided_seconds_ago)
                {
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
                item.for_good = for_good;
                item.at = at;
                item.again = again;
                ranked.push((item, state == ItemState::Approved, decided_micro, id));
            }
            let viewer = db.person().to_string();
            for shared in crate::mail_suggestions::today_items(&db, &viewer).await? {
                let id = shared.item.id;
                ranked.push((
                    shared.item,
                    shared.approved,
                    shared.decided_micro,
                    id,
                ));
            }
            ranked.sort_by(|a, b| {
                a.1.cmp(&b.1)
                    .then_with(|| match (a.1, b.1) {
                        (true, true) => b
                            .2
                            .unwrap_or(i64::MIN)
                            .cmp(&a.2.unwrap_or(i64::MIN)),
                        _ => std::cmp::Ordering::Equal,
                    })
                    .then_with(|| b.3.cmp(&a.3))
            });
            // Today shows the twenty rows approved most lately.
            let mut approved = 0;
            let mut items: Vec<TodayItem> = ranked
                .into_iter()
                .filter_map(|(item, is_approved, _, _)| {
                    if is_approved {
                        approved += 1;
                        (approved <= 20).then_some(item)
                    } else {
                        Some(item)
                    }
                })
                .collect();
            if items.iter().any(|item| item.about.is_some()) {
                // A name opens a sheet only when the workspace has that kind of sheet.
                let kinds = match read_only(&db, async |conn| sheet_kinds(&mut *conn).await).await
                {
                    Ok(kinds) => kinds,
                    Err(error) => {
                        tracing::warn!("Could not read which sheets the workspace has: {error:#}");
                        Vec::new()
                    }
                };
                for item in &mut items {
                    if item
                        .about
                        .as_ref()
                        .is_some_and(|about| !kinds.contains(&about.kind))
                    {
                        item.about = None;
                    }
                }
            }
            crate::mail_suggestions::add_emails(&db, &viewer, &mut items).await?;
            Ok(items)
        })
    }

    /// The waiting rows that stand for a structure change, in id order, each with its row
    /// id, title, up, down, rows and examples. Only rows that ask and stand for a structure
    /// change are given, for the person the database is open as, and none with a time.
    pub fn setup_waiting(
        &self,
    ) -> impl Future<Output = anyhow::Result<Vec<WaitingSetup>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let rows: Vec<WaitingSetupRow> = sqlx::query_as(
                "SELECT p.id, m.title, m.up_sql, m.down_sql, \
                        NULLIF(p.changes::text, '[]'), NULLIF(p.examples::text, '[]') \
                 FROM blank_core.proposals p \
                 JOIN blank_core.migrations m ON m.id = p.migration_id \
                 WHERE p.person = $1 AND p.status = 'waiting' AND p.run_at IS NULL \
                 ORDER BY p.id",
            )
            .bind(db.person())
            .fetch_all(db.core())
            .await
            .context("read the waiting setup changes")?;
            Ok(rows
                .into_iter()
                .map(|(id, title, up, down, rows, examples)| WaitingSetup {
                    id,
                    title,
                    up,
                    down,
                    rows,
                    examples,
                })
                .collect())
        })
    }

    /// The day as Today's title says it: `Friday, December 18, 2026`. It is the database's own
    /// day, the one that decides what `today` counts as today.
    pub fn day(&self) -> impl Future<Output = anyhow::Result<String>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            sqlx::query_scalar::<_, String>(
                "SELECT to_char(current_date, 'FMDay, FMMonth FMDD, YYYY')",
            )
            .fetch_one(db.core())
            .await
            .context("read the day")
        })
    }

    /// The database's own day, as Today's title says it and as `YYYY-MM-DD`, read in one
    /// query so the two can never disagree across midnight.
    pub fn day_and_date(
        &self,
    ) -> impl Future<Output = anyhow::Result<(String, String)>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            sqlx::query_as::<_, (String, String)>(
                "SELECT to_char(current_date, 'FMDay, FMMonth FMDD, YYYY'), \
                        to_char(current_date, 'YYYY-MM-DD')",
            )
            .fetch_one(db.core())
            .await
            .context("read the day")
        })
    }

    /// Takes a proposal that waits, needs a look or failed off Today for good, or cancels one
    /// that waits for its time. Nothing in the workspace changes and no scripts run. An
    /// approved row, a held row, one that runs and one already withdrawn are refused, with a
    /// plain reason and nothing changed.
    pub fn withdraw_proposal(
        &self,
        id: i64,
        actor: impl Into<String>,
    ) -> impl Future<Output = anyhow::Result<DecisionOutcome>> + Send + 'static {
        let actor = actor.into();
        let db = self.clone();
        self.run(async move {
            if crate::mail_suggestions::is_suggestion(&db, id).await? {
                return crate::mail_suggestions::withdraw(&db, id).await;
            }
            let person = db.person().to_string();
            let _guard = db.inner.org_writes.lock().await;
            let mut tx = db
                .core()
                .begin()
                .await
                .context("begin the withdraw transaction")?;
            let stands: Option<(String, bool)> = sqlx::query_as(
                "SELECT status, token IS NOT NULL FROM blank_core.proposals WHERE id = $1 AND person = $2 FOR UPDATE",
            )
            .bind(id)
            .bind(db.person())
            .fetch_optional(&mut *tx)
            .await
            .context("read the proposal's status")?;
            let refusal = match stands {
                None => Some(format!("There is no row with number {id}.")),
                Some((text, key)) => match ProposalStatus::from_db(&text)? {
                    ProposalStatus::Waiting | ProposalStatus::Failed => None,
                    ProposalStatus::Scheduled if key => Some(scheduled::runs_now(id)),
                    ProposalStatus::Scheduled => None,
                    ProposalStatus::Approved => Some(format!(
                        "Row {id} is approved. The person undoes approved rows themselves."
                    )),
                    ProposalStatus::Held => {
                        Some(format!("Row {id} is held, so it cannot be withdrawn."))
                    }
                    ProposalStatus::Withdrawn => {
                        Some(format!("Row {id} was already withdrawn."))
                    }
                },
            };
            if let Some(reason) = refusal {
                tx.rollback()
                    .await
                    .context("roll back the refused withdrawal")?;
                return Ok(DecisionOutcome::failed(reason, vec![person]));
            }
            sqlx::query(
                "UPDATE blank_core.proposals SET agreed_at = CASE status WHEN 'scheduled' THEN agreed_at END, status = 'withdrawn', withdrawn_at = now(), token = NULL, token_actor = NULL WHERE id = $1",
            )
            .bind(id)
            .execute(&mut *tx)
            .await
            .context("mark the proposal withdrawn")?;
            audit::record(
                &mut tx,
                &actor,
                "proposal.withdrawn",
                &format!("proposal:{id}"),
                None,
            )
            .await?;
            tx.commit()
                .await
                .context("commit the withdraw transaction")?;
            Ok(DecisionOutcome::done(vec![person]))
        })
    }

    /// Applies a waiting proposal's row changes and marks it approved, in one transaction. A
    /// row with a time is only approved by [`Database::agree_to_action`].
    pub fn approve_proposal(
        &self,
        id: i64,
        actor: impl Into<String>,
    ) -> impl Future<Output = anyhow::Result<DecisionOutcome>> + Send + 'static {
        let actor = actor.into();
        let db = self.clone();
        self.run(async move {
            if crate::mail_suggestions::is_suggestion(&db, id).await? {
                return crate::mail_suggestions::approve(&db, id, actor.clone()).await;
            }
            let _guard = db.inner.org_writes.lock().await;
            let key: Option<(String, String, String, Option<i64>)> = sqlx::query_as(
                "UPDATE blank_core.proposals SET token = gen_random_uuid(), token_actor = $2 WHERE id = $1 AND status = 'waiting' AND run_at IS NULL AND person = $3 AND function IS NULL RETURNING token::text, changes::text, stands::text, migration_id",
            )
            .bind(id)
            .bind(&actor)
            .bind(db.person())
            .fetch_optional(db.core())
            .await
            .context("issue the approve key")?;
            let Some((token, changes, stands, migration)) = key else {
                if is_withdrawn(&db, id).await? {
                    anyhow::bail!("proposal {id} was withdrawn and can no longer be approved");
                }
                anyhow::bail!("proposal {id} is not waiting for approval");
            };
            let agreed = Agreed {
                id,
                actor,
                token,
                changes,
                stands,
                migration,
            };
            carry_out(&db, &agreed, None).await
        })
    }

    /// Takes an approved proposal's row changes back. The proposal waits for approval again.
    pub fn undo_proposal(
        &self,
        id: i64,
        actor: impl Into<String>,
    ) -> impl Future<Output = anyhow::Result<DecisionOutcome>> + Send + 'static {
        let actor = actor.into();
        let db = self.clone();
        self.run(async move {
            if crate::mail_suggestions::is_suggestion(&db, id).await? {
                return crate::mail_suggestions::undo(&db, id, actor.clone()).await;
            }
            let person = db.person().to_string();
            let _guard = db.inner.org_writes.lock().await;
            let key: Option<(String, String, Option<i64>)> = sqlx::query_as(
                "UPDATE blank_core.proposals SET token = gen_random_uuid(), token_actor = $2 WHERE id = $1 AND status = 'approved' AND person = $3 AND function IS NULL RETURNING token::text, undo::text, migration_id",
            )
            .bind(id)
            .bind(&actor)
            .bind(db.person())
            .fetch_optional(db.core())
            .await
            .context("issue the undo key")?;
            let Some((token, undo, migration_id)) = key else {
                if is_withdrawn(&db, id).await? {
                    anyhow::bail!("proposal {id} was withdrawn and can no longer be undone");
                }
                anyhow::bail!("proposal {id} is not approved");
            };
            let rule: Option<Rule> = match migration_id {
                Some(migration_id) => {
                    let row: Option<(String, String, String)> = sqlx::query_as(
                        "UPDATE blank_core.migrations m SET token = gen_random_uuid(), token_actor = $2 WHERE m.id = $1 AND m.status = 'applied' AND m.apply_order = (SELECT max(apply_order) FROM blank_core.migrations WHERE status = 'applied') RETURNING token::text, up_sql, down_sql",
                    )
                    .bind(migration_id)
                    .bind(&actor)
                    .fetch_optional(db.core())
                    .await
                    .context("issue the migration's undo key")?;
                    match row {
                        Some((token, up, down)) => Some(Rule {
                            id: migration_id,
                            token,
                            up,
                            down,
                        }),
                        None => {
                            let message =
                                "A newer change to the workspace has to be undone first."
                                    .to_string();
                            record_undo_failure(
                                &db,
                                id,
                                &actor,
                                &message,
                                &message,
                                dry_run::RefusalKind::Other,
                            )
                            .await?;
                            return Ok(DecisionOutcome::failed(message, vec![person]));
                        }
                    }
                }
                None => None,
            };

            let mut conn = db.org().acquire().await.context("take an org connection")?;
            let result: anyhow::Result<StepOutcome> = async {
                let mut tx = sqlx::Connection::begin(&mut *conn)
                    .await
                    .context("begin the undo transaction")?;
                if rule.is_some() {
                    sqlx::query(
                        "SELECT set_config('role', 'org', true) \
                         WHERE pg_has_role(session_user, 'org', 'SET')",
                    )
                    .execute(&mut *tx)
                    .await
                    .context("switch to org for the structure undo")?;
                }
                match undo_in_tx(&mut tx, id, &token, &undo, rule.as_ref()).await {
                    Ok(StepOutcome::Done) => {
                        tx.commit()
                            .await
                            .context("commit the undo transaction")?;
                        Ok(StepOutcome::Done)
                    }
                    Ok(StepOutcome::Failed(failure)) => {
                        tx.rollback()
                            .await
                            .context("roll back the undo transaction")?;
                        Ok(StepOutcome::Failed(failure))
                    }
                    Err(error) => {
                        let _ = tx.rollback().await;
                        Err(error)
                    }
                }
            }
            .await;
            crate::close_quietly(conn).await;
            match result? {
                StepOutcome::Done => Ok(DecisionOutcome::done(vec![person])),
                StepOutcome::Failed(failure) => {
                    record_undo_failure(
                        &db,
                        id,
                        &actor,
                        &failure.technical,
                        &failure.for_person,
                        failure.kind,
                    )
                    .await?;
                    if let Some(rule) = &rule {
                        crate::migrations::record_undo_failure(
                            &db,
                            rule.id,
                            &actor,
                            &failure.technical,
                        )
                        .await?;
                    }
                    Ok(DecisionOutcome::failed(failure.technical, vec![person]))
                }
            }
        })
    }
}

/// Tries row changes with one login's own rights and takes everything back, including the
/// numbers any insert handed out. The trial runs on a superuser connection switched to the
/// login for the length of a savepoint, so the login's own grants and rules decide.
pub(crate) async fn try_rows_for(
    db: &Database,
    login: &str,
    changes: &str,
) -> anyhow::Result<Option<String>> {
    // Nothing else writes to the workspace meanwhile: the trial gives back the numbers
    // its sequences handed out.
    let _guard = db.inner.org_writes.lock().await;
    let mut conn = db
        .inner
        .admin
        .acquire()
        .await
        .context("take a connection for the trial")?;
    let mut tx = sqlx::Connection::begin(&mut *conn)
        .await
        .context("begin the trial transaction")?;
    sqlx::query("SET LOCAL statement_timeout = '30s'")
        .execute(&mut *tx)
        .await
        .context("set the trial statement timeout")?;
    let sequences: Vec<(String, Option<i64>, i64)> = sqlx::query_as(
        "SELECT sequencename::text, last_value, start_value \
           FROM pg_catalog.pg_sequences WHERE schemaname = 'org'",
    )
    .fetch_all(&mut *tx)
    .await
    .context("read the sequences before the trial")?;
    sqlx::query("SAVEPOINT try_rows")
        .execute(&mut *tx)
        .await
        .context("start the row trial savepoint")?;
    let switched = sqlx::query("SELECT set_config('role', $1, true)")
        .bind(login)
        .execute(&mut *tx)
        .await;
    let tried: Result<Option<String>, sqlx::Error> = match switched {
        Ok(_) => match sqlx::query("SELECT blank.apply_changes($1::jsonb)")
            .bind(changes)
            .execute(&mut *tx)
            .await
        {
            Ok(_) => Ok(None),
            Err(sqlx::Error::Database(database)) => {
                Ok(Some(dry_run::refusal_message(database.as_ref())))
            }
            Err(error) => Err(error),
        },
        Err(sqlx::Error::Database(database)) => {
            Ok(Some(dry_run::refusal_message(database.as_ref())))
        }
        Err(error) => Err(error),
    };
    let _ = sqlx::query("ROLLBACK TO SAVEPOINT try_rows")
        .execute(&mut *tx)
        .await;
    let _ = sqlx::query("RESET ROLE").execute(&mut *tx).await;
    let rollback = tx
        .rollback()
        .await
        .context("roll back the trial transaction");
    let reset = if rollback.is_ok() {
        restore_org_sequences(&mut conn, &sequences).await
    } else {
        Ok(())
    };
    match (tried, rollback, reset) {
        (Ok(why), Ok(()), Ok(())) => Ok(why),
        (Err(error), _, _) => Err(error).context("try the row changes"),
        (Ok(_), Err(error), _) => Err(error),
        (Ok(_), Ok(()), Err(error)) => Err(error),
    }
}

async fn restore_org_sequences(
    conn: &mut PgConnection,
    sequences: &[(String, Option<i64>, i64)],
) -> anyhow::Result<()> {
    let now: Vec<(String, Option<i64>)> = sqlx::query_as(
        "SELECT sequencename::text, last_value \
           FROM pg_catalog.pg_sequences WHERE schemaname = 'org'",
    )
    .fetch_all(&mut *conn)
    .await
    .context("read where the sequences stand after the trial")?;
    for (name, last, start) in sequences {
        let Some((_, current)) = now.iter().find(|(known, _)| known == name) else {
            continue;
        };
        if current == last {
            continue;
        }
        let (value, called) = match last {
            Some(last) => (*last, true),
            None => (*start, false),
        };
        sqlx::query("SELECT pg_catalog.setval(pg_catalog.format('org.%I', $1)::regclass, $2, $3)")
            .bind(name)
            .bind(value)
            .bind(called)
            .execute(&mut *conn)
            .await
            .with_context(|| format!("put sequence {name} back after the trial"))?;
    }
    Ok(())
}
