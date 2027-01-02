//! Actions with a time: rows of Today that wait for it once a person approved them, and then
//! run by themselves. Every change of where one stands is a single step that says what it must
//! find, so that nothing runs twice when two things happen at once.

mod files;

use std::future::Future;

use anyhow::Context;
use sqlx::AssertSqlSafe;

pub use files::FileBack;

use crate::{
    Database, DecisionOutcome, Outcome, audit, mail_suggestions,
    proposals::{Agreed, ProposalStatus, carry_out},
};

/// Why an action ended that the person stopped.
pub(crate) const STOPPED: &str = "You stopped it.";

/// Why an action ended that was running when Blank closed.
const CLOSED: &str = "Blank closed while this was running. Check what went through before you try \
                      again.";

/// How late an action may begin before it counts as late.
const LATE: &str = "interval '2 minutes'";

/// How many rows are read at once at most.
const MOST_ROWS: u32 = 200;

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

/// An action whose time has come. Whoever took it runs it, and nobody else.
pub struct DueAction {
    pub id: i64,
    /// The login it runs as.
    pub person: String,
    pub work: DueWork,
    /// The one-time key that records how it went.
    key: String,
}

/// What a due action does.
pub enum DueWork {
    /// It changes rows, or how the workspace is built.
    Changes,
    /// It runs a function, kept as JSON text (an object).
    Function(String),
    /// It edits a file, kept as JSON text (an object).
    File(String),
}

/// How a due action ended that wasn't a change in the database.
pub enum ActionEnd {
    Done,
    Failed {
        /// The reason as the row keeps it, for Today and the Scheduled page.
        why: String,
        /// Whether trying again can help.
        again: bool,
    },
}

/// One part of a person's actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionPart {
    Running,
    Scheduled,
    Over,
}

impl ActionPart {
    /// Which rows belong to it, as the indexes name them, and the time they are sorted by.
    fn sql(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Running => (
                "status = 'scheduled' AND token IS NOT NULL",
                "started_at",
                "",
            ),
            Self::Scheduled => ("status = 'scheduled' AND token IS NULL", "run_at", ""),
            Self::Over => (
                "run_at IS NOT NULL AND status IN ('approved', 'failed')",
                "decided_at",
                "DESC",
            ),
        }
    }
}

/// One action with a time, as a page shows it in a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionRow {
    pub id: i64,
    pub name: String,
    pub status: ProposalStatus,
    pub running: bool,
    /// When it will run, when it began or when it ended, in seconds since 1970.
    pub at: i64,
    /// How many seconds late it began, when it was late.
    pub late: Option<i64>,
    /// How far it is while it runs, as JSON text.
    pub progress: Option<String>,
}

/// One action with a time, with everything that is known about it. It has no `Debug`, so that
/// a person's words are never printed by accident.
#[derive(Clone, PartialEq, Eq)]
pub struct Action {
    pub row: ActionRow,
    /// What the row says, as JSON text (an object).
    pub card: String,
    /// Why it couldn't be done, or not be taken back, as the row keeps it.
    pub error: Option<String>,
    pub again: bool,
    /// Whether it can be taken back.
    pub undo: bool,
    /// Whether it edits a file. Taking it back needs the file from before.
    pub file: bool,
    pub agreed_at: Option<i64>,
    /// The words it was asked for with.
    pub asked: Option<ActionAsked>,
}

/// The request an action was prepared in.
#[derive(Clone, PartialEq, Eq)]
pub struct ActionAsked {
    pub words: String,
    /// The name of whoever asked, when it was somebody else.
    pub by: Option<String>,
    pub at: i64,
}

type ActionDbRow = (
    i64,
    String,
    String,
    bool,
    Option<i64>,
    Option<i64>,
    Option<String>,
);

type DueDbRow = (i64, String, String, Option<String>, Option<String>);

fn row_of(row: ActionDbRow) -> anyhow::Result<ActionRow> {
    let (id, name, status, running, at, late, progress) = row;
    Ok(ActionRow {
        id,
        name,
        status: ProposalStatus::from_db(&status)?,
        running,
        at: at.unwrap_or_default(),
        late,
        progress,
    })
}

/// The columns of an [`ActionRow`], with the time it is sorted by.
fn columns(time: &str) -> String {
    format!(
        "p.id, coalesce(p.card->>'name', ''), p.status, \
         p.status = 'scheduled' AND p.token IS NOT NULL, \
         floor(extract(epoch FROM {time}))::bigint, \
         CASE WHEN p.started_at > greatest(p.run_at, p.agreed_at) + {LATE} \
              THEN floor(extract(epoch FROM p.started_at - greatest(p.run_at, p.agreed_at)))::bigint END, \
         CASE WHEN p.status = 'scheduled' THEN p.progress::text END"
    )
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
    /// couldn't be done before and trying again can help. One made from an email is theirs
    /// alone from now on. Gives as well who else had it on Today.
    pub fn agree_to_action(
        &self,
        id: i64,
    ) -> impl Future<Output = anyhow::Result<(ActionAgreed, Vec<String>)>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let others = mail_suggestions::hand_over(&db, id).await?;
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
                let agreed = match due {
                    true => ActionAgreed::Due,
                    false => ActionAgreed::Waits(at),
                };
                return Ok((agreed, others));
            }
            let timed: Option<bool> = sqlx::query_scalar(
                "SELECT run_at IS NOT NULL FROM blank_core.proposals WHERE id = $1 AND person = $2",
            )
            .bind(id)
            .bind(db.person())
            .fetch_optional(db.core())
            .await
            .context("ask whether a row has a time")?;
            let agreed = match timed {
                Some(true) => ActionAgreed::Decided,
                _ => ActionAgreed::NoTime,
            };
            Ok((agreed, others))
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

    /// How many seconds are left until the next action of anybody. `None`: none waits.
    pub fn next_action(
        &self,
    ) -> impl Future<Output = anyhow::Result<Option<f64>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            sqlx::query_scalar(
                "SELECT extract(epoch FROM run_at - clock_timestamp())::float8 \
                   FROM blank_core.proposals WHERE status = 'scheduled' AND token IS NULL \
                  ORDER BY run_at, id LIMIT 1",
            )
            .fetch_optional(db.core())
            .await
            .context("read when the next action runs")
        })
    }

    /// Takes the action whose time came first, of whoever it is.
    pub fn take_due_action(
        &self,
    ) -> impl Future<Output = anyhow::Result<Option<DueAction>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let due: Option<DueDbRow> = sqlx::query_as(
                "UPDATE blank_core.proposals \
                    SET token = gen_random_uuid(), token_actor = person, \
                        started_at = date_trunc('second', now()) \
                  WHERE id = (SELECT id FROM blank_core.proposals \
                               WHERE status = 'scheduled' AND token IS NULL AND run_at <= now() \
                               ORDER BY run_at, id LIMIT 1 FOR UPDATE SKIP LOCKED) \
                  RETURNING id, person, token::text, function::text, file::text",
            )
            .fetch_optional(db.core())
            .await
            .context("take the next action")?;
            Ok(due.map(|(id, person, key, function, file)| DueAction {
                id,
                person,
                key,
                work: match (function, file) {
                    (Some(function), _) => DueWork::Function(function),
                    (None, Some(file)) => DueWork::File(file),
                    (None, None) => DueWork::Changes,
                },
            }))
        })
    }

    /// Makes the changes of a due action with the rights of the person the database is open
    /// as, and keeps how it went.
    pub fn run_action_changes(
        &self,
        due: &DueAction,
        stop: Stop,
    ) -> impl Future<Output = anyhow::Result<DecisionOutcome>> + Send + 'static {
        let db = self.clone();
        let (id, key) = (due.id, due.key.clone());
        self.run(async move {
            let _guard = db.inner.org_writes.lock().await;
            let kept: Option<(String, String, Option<i64>)> = sqlx::query_as(
                "SELECT changes::text, stands::text, migration_id FROM blank_core.proposals \
                  WHERE id = $1 AND token = $2::uuid AND status = 'scheduled'",
            )
            .bind(id)
            .bind(&key)
            .fetch_optional(db.core())
            .await
            .context("read what an action changes")?;
            let (changes, stands, migration) = kept.context("the action is not running")?;
            let agreed = Agreed {
                id,
                actor: db.person().to_string(),
                token: key,
                changes,
                stands,
                migration,
            };
            carry_out(&db, &agreed, Some(stop)).await
        })
    }

    /// Keeps how a due action went that wasn't a change in the database.
    pub fn action_ended(
        &self,
        due: &DueAction,
        end: ActionEnd,
    ) -> impl Future<Output = anyhow::Result<DecisionOutcome>> + Send + 'static {
        let db = self.clone();
        let (id, key, person) = (due.id, due.key.clone(), due.person.clone());
        self.run(async move {
            let (status, why, again, action) = match end {
                ActionEnd::Done => ("approved", None, false, "proposal.approved"),
                ActionEnd::Failed { why, again } => ("failed", Some(why), again, "proposal.failed"),
            };
            sqlx::query(
                "UPDATE blank_core.proposals \
                    SET status = $3, error = $4, again = $5, token = NULL, token_actor = NULL, \
                        decided_at = date_trunc('second', now()) \
                  WHERE id = $1 AND token = $2::uuid AND status = 'scheduled'",
            )
            .bind(id)
            .bind(&key)
            .bind(status)
            .bind(&why)
            .bind(again)
            .execute(db.core())
            .await
            .context("keep how an action went")?;
            note(&db, &person, action, id, why.as_deref()).await?;
            Ok(match why {
                None => DecisionOutcome::done(vec![person]),
                Some(why) => DecisionOutcome::failed(why, vec![person]),
            })
        })
    }

    /// Puts an action back on Today that nobody can run any more, such as one of a person who
    /// may no longer log in. It waits for a new yes.
    pub fn let_go_of_action(
        &self,
        due: &DueAction,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let db = self.clone();
        let (id, key) = (due.id, due.key.clone());
        self.run(async move {
            sqlx::query(AssertSqlSafe(format!(
                "{WAIT_AGAIN} AND id = $1 AND token = $2::uuid"
            )))
            .bind(id)
            .bind(&key)
            .execute(db.core())
            .await
            .context("put an action back on Today")?;
            Ok(())
        })
    }

    /// Hands the action of somebody who may no longer log in to the admin, as one that couldn't
    /// run: trying it again is up to them. Gives `false` and leaves it alone when it came from
    /// that person's own mailbox.
    pub fn hand_action_over(
        &self,
        due: &DueAction,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let db = self.clone();
        let (id, key, person) = (due.id, due.key.clone(), due.person.clone());
        self.run(async move {
            let why: Option<String> = sqlx::query_scalar(
                "UPDATE blank_core.proposals p \
                    SET person = 'admin', status = 'failed', again = true, token = NULL, \
                        token_actor = NULL, decided_at = date_trunc('second', now()), \
                        error = $3 || coalesce( \
                            (SELECT coalesce(nullif(btrim(w.name), ''), w.email) \
                               FROM blank_core.people w WHERE w.login = p.person), p.person) \
                            || ' was removed before this ran.' \
                  WHERE p.id = $1 AND p.token = $2::uuid AND p.status = 'scheduled' \
                    AND NOT EXISTS (SELECT 1 FROM blank_core.mail_suggestions s WHERE s.id = p.id) \
                  RETURNING p.error",
            )
            .bind(id)
            .bind(&key)
            .bind(blank_core::WHOLE_REASON_PREFIX)
            .fetch_optional(db.core())
            .await
            .context("hand an action to the admin")?;
            if let Some(why) = &why {
                note(&db, &person, "proposal.failed", id, Some(why)).await?;
            }
            Ok(why.is_some())
        })
    }

    /// Looks after the actions that were running when Blank stopped. Changes in the database
    /// are made all at once: what is still marked as running didn't go through and runs
    /// again. How far a function or an edit to a file came nobody knows, so a person decides.
    pub fn recover_actions(&self) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            sqlx::query(
                "UPDATE blank_core.proposals \
                    SET token = NULL, token_actor = NULL, started_at = NULL, progress = NULL \
                  WHERE status = 'scheduled' AND token IS NOT NULL \
                    AND function IS NULL AND file IS NULL",
            )
            .execute(db.core())
            .await
            .context("let the interrupted actions run again")?;
            sqlx::query(
                "UPDATE blank_core.proposals \
                    SET status = 'failed', error = $1, again = true, token = NULL, \
                        token_actor = NULL, decided_at = date_trunc('second', now()) \
                  WHERE status = 'scheduled' AND token IS NOT NULL",
            )
            .bind(format!("{}{CLOSED}", blank_core::WHOLE_REASON_PREFIX))
            .execute(db.core())
            .await
            .context("end the interrupted actions")?;
            sqlx::query(
                "UPDATE blank_core.proposals SET token = NULL, token_actor = NULL \
                  WHERE status = 'approved' AND token IS NOT NULL AND file IS NOT NULL",
            )
            .execute(db.core())
            .await
            .context("let go of the files that were being taken back")?;
            Ok(())
        })
    }

    /// How many actions of this person wait for their time.
    pub fn scheduled_count(&self) -> impl Future<Output = anyhow::Result<u64>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let (rows, _, _) = ActionPart::Scheduled.sql();
            let count: i64 = sqlx::query_scalar(AssertSqlSafe(format!(
                "SELECT count(*) FROM blank_core.proposals WHERE person = $1 AND {rows}"
            )))
            .bind(db.person())
            .fetch_one(db.core())
            .await
            .context("count the scheduled actions")?;
            Ok(count.unsigned_abs())
        })
    }

    /// Some actions of this person whose name holds `find`, after the row at a time and with
    /// an id, and how many there are in all.
    pub fn actions(
        &self,
        part: ActionPart,
        find: String,
        after: Option<(i64, i64)>,
        limit: u32,
    ) -> impl Future<Output = anyhow::Result<(Vec<ActionRow>, u64)>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let (rows, time, order) = part.sql();
            let found = "($2 = '' OR strpos(p.find, lower($2)) > 0)";
            let beyond = if order.is_empty() { ">" } else { "<" };
            let (at, id) = after.unzip();
            let most = i64::from(limit.min(MOST_ROWS));
            let read: Vec<ActionDbRow> = sqlx::query_as(AssertSqlSafe(format!(
                "SELECT {} FROM blank_core.proposals p \
                  WHERE p.id IN (SELECT p.id FROM blank_core.proposals p \
                      WHERE p.person = $1 AND {rows} AND {found} \
                        AND ($3::float8 IS NULL \
                             OR (p.{time}, p.id) {beyond} (to_timestamp($3), $4)) \
                      ORDER BY p.{time} {order}, p.id {order} LIMIT $5) \
                  ORDER BY p.{time} {order}, p.id {order}",
                columns(&format!("p.{time}"))
            )))
            .bind(db.person())
            .bind(find.trim())
            .bind(at.map(|at| at as f64))
            .bind(id)
            .bind(most)
            .fetch_all(db.core())
            .await
            .context("read the actions with a time")?;
            let read: anyhow::Result<Vec<ActionRow>> = read.into_iter().map(row_of).collect();
            let read = read?;
            if at.is_none() && read.len() < most as usize {
                // These are all of them.
                let count = read.len() as u64;
                return Ok((read, count));
            }
            let count: i64 = sqlx::query_scalar(AssertSqlSafe(format!(
                "SELECT count(*) FROM blank_core.proposals p \
                  WHERE p.person = $1 AND {rows} AND {found}"
            )))
            .bind(db.person())
            .bind(find.trim())
            .fetch_one(db.core())
            .await
            .context("count the actions with a time")?;
            Ok((read, count.unsigned_abs()))
        })
    }

    /// One action of this person that has its yes or is over.
    pub fn action(
        &self,
        id: i64,
    ) -> impl Future<Output = anyhow::Result<Option<Action>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let row: Option<ActionDbRow> = sqlx::query_as(AssertSqlSafe(format!(
                "SELECT {} FROM blank_core.proposals p \
                  WHERE p.id = $1 AND p.person = $2 AND p.run_at IS NOT NULL \
                    AND p.status IN ('scheduled', 'approved', 'failed')",
                columns(
                    "CASE WHEN p.status <> 'scheduled' THEN p.decided_at \
                          WHEN p.token IS NULL THEN p.run_at ELSE p.started_at END"
                )
            )))
            .bind(id)
            .bind(db.person())
            .fetch_optional(db.core())
            .await
            .context("read an action with a time")?;
            let Some(row) = row else {
                return Ok(None);
            };
            let (card, error, again, undo, file, agreed_at): (
                String,
                Option<String>,
                bool,
                bool,
                bool,
                Option<i64>,
            ) = sqlx::query_as(
                "SELECT card::text, error, again, \
                        status = 'approved' AND (function IS NULL OR function->'undo' IS NOT NULL), \
                        file IS NOT NULL, \
                        floor(extract(epoch FROM agreed_at))::bigint \
                   FROM blank_core.proposals WHERE id = $1",
            )
            .bind(id)
            .fetch_one(db.core())
            .await
            .context("read what an action says")?;
            // The number of a request can mean another one in a copy: that one is newer.
            let asked: Option<(String, Option<String>, i64)> = sqlx::query_as(
                "SELECT t.said, CASE WHEN th.person <> p.person THEN coalesce(w.name, th.person) END, \
                        floor(extract(epoch FROM t.created_at))::bigint \
                   FROM blank_core.proposals p \
                   JOIN blank_core.turns t ON t.id = p.turn_id AND t.created_at <= p.created_at \
                   JOIN blank_core.threads th ON th.id = t.thread_id \
                   LEFT JOIN blank_core.people w ON w.login = th.person \
                  WHERE p.id = $1",
            )
            .bind(id)
            .fetch_optional(db.core())
            .await
            .context("read the words an action was asked for with")?;
            Ok(Some(Action {
                row: row_of(row)?,
                card,
                error,
                again,
                undo,
                file,
                agreed_at,
                asked: asked.map(|(words, by, at)| ActionAsked { words, by, at }),
            }))
        })
    }
}

/// Puts actions that wait for their time, or run, back on Today.
pub(crate) const WAIT_AGAIN: &str = "UPDATE blank_core.proposals \
    SET status = 'waiting', agreed_at = NULL, started_at = NULL, progress = NULL, \
        token = NULL, token_actor = NULL \
  WHERE status = 'scheduled'";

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
