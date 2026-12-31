use crate::Database;
use anyhow::Context;
use blank_core::{Turn, TurnFailure, TurnState};

/// A turn as the queries below return it: id, thread, status, activity, summary, failure,
/// error.
type TurnDbRow = (
    i64,
    i64,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

/// A turn that was taken to be run, as `claim_turn` reads it: the turn, then what the
/// person said, the context, whether they spoke it, the thread's AI and the AI's name for
/// the thread.
type WorkDbRow = (
    i64,
    i64,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
    String,
    bool,
    String,
    Option<String>,
    String,
);

/// The workspace database's own now: the date and time on the clock its sessions show times
/// in, with the name of that time zone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Now {
    /// The day of the week, from 1 for Monday to 7 for Sunday.
    pub weekday: i32,
    /// The day of the month, from 1 to 31.
    pub day: i32,
    /// The month, from 1 for January to 12 for December.
    pub month: i32,
    /// The year.
    pub year: i32,
    /// The hour of the day, from 0 to 23.
    pub hour: i32,
    /// The minute of the hour, from 0 to 59.
    pub minute: i32,
    /// The time zone times and dates are shown in, as the tz database names it, such as
    /// "Asia/Kolkata".
    pub zone: String,
}

/// A request to store as a turn.
#[derive(Clone, PartialEq, Eq)]
pub struct NewTurn {
    /// The id the app made for the request: 8 to 64 letters, digits, `-` or `_`.
    pub request: String,
    /// The thread to go on in. `None` starts a new one.
    pub thread: Option<i64>,
    /// The AI a new thread runs on, for example `claude`.
    pub agent: String,
    /// The person's own words.
    pub said: String,
    /// What the person was looking at, as JSON text (a list).
    pub context: String,
    /// Whether the person spoke the words rather than typed them.
    pub spoken: bool,
}

/// A turn that was taken to be run, with what the AI needs for it.
#[derive(Clone, PartialEq, Eq)]
pub struct TurnWork {
    pub turn: Turn,
    /// The login of the person whose request it is.
    pub person: String,
    /// The AI the turn's thread runs on.
    pub agent: String,
    /// The AI's own name for the conversation, if it has given one.
    pub session: Option<String>,
    /// The person's own words.
    pub said: String,
    /// What the person was looking at, as JSON text (a list).
    pub context: String,
    /// Whether the person spoke the words rather than typed them.
    pub spoken: bool,
}

/// How a turn ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurnEnd {
    /// `Completed`, `Stopped` or `Failed`.
    pub state: TurnState,
    /// The AI's last words.
    pub summary: Option<String>,
    /// Why it did not complete.
    pub failure: Option<TurnFailure>,
    /// The same in the AI's own words.
    pub error: Option<String>,
}

fn turn(row: TurnDbRow) -> anyhow::Result<Turn> {
    let (id, thread, status, activity, summary, failure, error) = row;
    let state =
        TurnState::from_code(&status).with_context(|| format!("unknown turn status: {status}"))?;
    let failure = match failure {
        Some(code) => Some(
            TurnFailure::from_code(&code)
                .with_context(|| format!("unknown turn failure: {code}"))?,
        ),
        None => None,
    };
    Ok(Turn {
        id,
        thread,
        state,
        started: None,
        quiet: None,
        steps: Vec::new(),
        preview: None,
        activity,
        summary,
        failure,
        error,
    })
}

impl Database {
    /// The workspace database's own now: the local date and time in the time zone its
    /// sessions use for showing times, with that zone's name.
    pub fn now(&self) -> impl Future<Output = anyhow::Result<Now>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let (weekday, day, month, year, hour, minute, zone): (
                i32,
                i32,
                i32,
                i32,
                i32,
                i32,
                String,
            ) = sqlx::query_as(
                "SELECT EXTRACT(ISODOW FROM LOCALTIMESTAMP)::int4, EXTRACT(DAY FROM LOCALTIMESTAMP)::int4, EXTRACT(MONTH FROM LOCALTIMESTAMP)::int4, EXTRACT(YEAR FROM LOCALTIMESTAMP)::int4, EXTRACT(HOUR FROM LOCALTIMESTAMP)::int4, EXTRACT(MINUTE FROM LOCALTIMESTAMP)::int4, current_setting('TimeZone')",
            )
            .fetch_one(db.core())
            .await
            .context("read the workspace database's now")?;
            Ok(Now {
                weekday,
                day,
                month,
                year,
                hour,
                minute,
                zone,
            })
        })
    }

    /// Stores a request as a turn that waits to be run. A request that was stored before
    /// gives its turn back as it stands now, and nothing is added.
    pub fn add_turn(
        &self,
        new: NewTurn,
    ) -> impl Future<Output = anyhow::Result<Turn>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let mut tx = db
                .core()
                .begin()
                .await
                .context("begin the turn transaction")?;
            let known: Option<TurnDbRow> = sqlx::query_as(
                "SELECT t.id, t.thread_id, t.status, t.activity, t.summary, t.failure, t.error \
                   FROM blank_core.turns t \
                   JOIN blank_core.threads th ON th.id = t.thread_id \
                  WHERE t.request = $1 AND th.person = $2",
            )
            .bind(&new.request)
            .bind(db.person())
            .fetch_optional(&mut *tx)
            .await
            .context("look for the request")?;
            if let Some(row) = known {
                return turn(row);
            }
            let thread: i64 = match new.thread {
                Some(id) => {
                    let known: Option<i64> = sqlx::query_scalar(
                        "SELECT id FROM blank_core.threads WHERE id = $1 AND person = $2 AND agent = $3",
                    )
                    .bind(id)
                    .bind(db.person())
                    .bind(&new.agent)
                    .fetch_optional(&mut *tx)
                    .await
                    .context("look for the thread")?;
                    known.with_context(|| format!("there is no thread {id}"))?
                }
                None => sqlx::query_scalar(
                    "INSERT INTO blank_core.threads (agent, person) VALUES ($1, $2) RETURNING id",
                )
                .bind(&new.agent)
                .bind(db.person())
                .fetch_one(&mut *tx)
                .await
                .context("start a thread")?,
            };
            let row: TurnDbRow = sqlx::query_as(
                "INSERT INTO blank_core.turns (thread_id, request, said, context, spoken) VALUES ($1, $2, $3, $4::jsonb, $5) RETURNING id, thread_id, status, activity, summary, failure, error",
            )
            .bind(thread)
            .bind(&new.request)
            .bind(&new.said)
            .bind(&new.context)
            .bind(new.spoken)
            .fetch_one(&mut *tx)
            .await
            .context("store the turn")?;
            tx.commit()
                .await
                .context("commit the turn transaction")?;
            turn(row)
        })
    }

    /// Whether the person using Blank is the workspace's admin: whether Postgres lets them
    /// act as `org`.
    pub fn person_is_admin(&self) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            sqlx::query_scalar("SELECT pg_has_role(session_user, 'org', 'SET')")
                .fetch_one(db.org())
                .await
                .context("read whether the person is the workspace's admin")
        })
    }

    /// Takes the oldest turn that waits for a person who has none running, and marks it
    /// running, while fewer than `most` turns run. `None` when none can be taken.
    pub fn claim_turn(
        &self,
        most: usize,
    ) -> impl Future<Output = anyhow::Result<Option<TurnWork>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let row: Option<WorkDbRow> = sqlx::query_as(
                "UPDATE blank_core.turns t SET status = 'running', started_at = now() FROM blank_core.threads th WHERE th.id = t.thread_id AND (SELECT count(*) FROM blank_core.turns WHERE status = 'running') < $1 AND t.id = (SELECT c.id FROM blank_core.turns c JOIN blank_core.threads cth ON cth.id = c.thread_id WHERE c.status = 'queued' AND NOT EXISTS (SELECT 1 FROM blank_core.turns r JOIN blank_core.threads rth ON rth.id = r.thread_id WHERE r.status = 'running' AND rth.person = cth.person) ORDER BY c.id LIMIT 1 FOR UPDATE OF c SKIP LOCKED) RETURNING t.id, t.thread_id, t.status, t.activity, t.summary, t.failure, t.error, t.said, t.context::text, t.spoken, th.agent, th.session, th.person",
            )
            .bind(most as i64)
            .fetch_optional(db.core())
            .await
            .context("take the next turn")?;
            let Some(row) = row else {
                return Ok(None);
            };
            let (
                id,
                thread,
                status,
                activity,
                summary,
                failure,
                error,
                said,
                context,
                spoken,
                agent,
                session,
                person,
            ) = row;
            Ok(Some(TurnWork {
                turn: turn((id, thread, status, activity, summary, failure, error))?,
                person,
                agent,
                session,
                said,
                context,
                spoken,
            }))
        })
    }

    /// Says what a running turn is doing now, or with `None` that it says nothing. Gives the
    /// turn as it stands then, or `None` for a turn that is not running.
    pub fn set_turn_activity(
        &self,
        id: i64,
        activity: Option<String>,
    ) -> impl Future<Output = anyhow::Result<Option<Turn>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let row: Option<TurnDbRow> = sqlx::query_as(
                "UPDATE blank_core.turns SET activity = $2 WHERE id = $1 AND status = 'running' RETURNING id, thread_id, status, activity, summary, failure, error",
            )
            .bind(id)
            .bind(&activity)
            .fetch_optional(db.core())
            .await
            .context("say what the turn is doing")?;
            row.map(turn).transpose()
        })
    }

    /// Ends a running turn. Gives the turn as it stands then, or `None` for a turn that is
    /// not running.
    pub fn end_turn(
        &self,
        id: i64,
        end: TurnEnd,
    ) -> impl Future<Output = anyhow::Result<Option<Turn>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            anyhow::ensure!(
                end.state.is_over(),
                "a turn cannot end as {}",
                end.state.code()
            );
            let row: Option<TurnDbRow> = sqlx::query_as(
                "UPDATE blank_core.turns SET status = $2, activity = NULL, summary = $3, failure = $4, error = $5, ended_at = now() WHERE id = $1 AND status = 'running' RETURNING id, thread_id, status, activity, summary, failure, error",
            )
            .bind(id)
            .bind(end.state.code())
            .bind(&end.summary)
            .bind(end.failure.map(TurnFailure::code))
            .bind(&end.error)
            .fetch_optional(db.core())
            .await
            .context("end the turn")?;
            row.map(turn).transpose()
        })
    }

    /// Takes a turn that still waits out of the queue: it ends as stopped. Gives the turn
    /// as it stands then, or `None` for a turn that does not wait.
    pub fn drop_turn(
        &self,
        id: i64,
    ) -> impl Future<Output = anyhow::Result<Option<Turn>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let row: Option<TurnDbRow> = sqlx::query_as(
                "UPDATE blank_core.turns SET status = 'stopped', ended_at = now() WHERE id = $1 AND status = 'queued' RETURNING id, thread_id, status, activity, summary, failure, error",
            )
            .bind(id)
            .fetch_optional(db.core())
            .await
            .context("take the turn out of the queue")?;
            row.map(turn).transpose()
        })
    }

    /// The turns of the named people that still wait or run: id, login, status.
    pub fn active_turns_of(
        &self,
        people: &[String],
    ) -> impl Future<Output = anyhow::Result<Vec<(i64, String, String)>>> + Send + 'static {
        let db = self.clone();
        let people = people.to_vec();
        self.run(async move {
            let rows: Vec<(i64, String, String)> = sqlx::query_as(
                "SELECT t.id, th.person, t.status FROM blank_core.turns t JOIN blank_core.threads th ON th.id = t.thread_id WHERE th.person = ANY($1) AND t.status IN ('queued', 'running') ORDER BY t.id",
            )
            .bind(&people)
            .fetch_all(db.core())
            .await
            .context("read the active turns of people")?;
            Ok(rows)
        })
    }

    /// Whether any turn waits or runs.
    pub fn has_active_turn(&self) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let active: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM blank_core.turns WHERE status IN ('queued', 'running'))",
            )
            .fetch_one(db.core())
            .await
            .context("look for turns that wait or run")?;
            Ok(active)
        })
    }

    /// Whether the turn with this id is the request of `person`.
    pub fn turn_belongs(
        &self,
        id: i64,
        person: &str,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        self.run(async move {
            let belongs: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM blank_core.turns t JOIN blank_core.threads th ON th.id = t.thread_id WHERE t.id = $1 AND th.person = $2)",
            )
            .bind(id)
            .bind(&person)
            .fetch_one(db.core())
            .await
            .context("look whose turn it is")?;
            Ok(belongs)
        })
    }

    /// Takes a turn that still waits for `person` out of the queue: it ends as stopped.
    pub fn drop_turn_owned(
        &self,
        id: i64,
        person: &str,
    ) -> impl Future<Output = anyhow::Result<Option<Turn>>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        self.run(async move {
            let row: Option<TurnDbRow> = sqlx::query_as(
                "UPDATE blank_core.turns SET status = 'stopped', ended_at = now() WHERE id = $1 AND status = 'queued' AND thread_id IN (SELECT id FROM blank_core.threads WHERE person = $2) RETURNING id, thread_id, status, activity, summary, failure, error",
            )
            .bind(id)
            .bind(&person)
            .fetch_optional(db.core())
            .await
            .context("take the turn out of the queue")?;
            row.map(turn).transpose()
        })
    }

    /// Ends every turn that a server which stopped left waiting or running. They are never
    /// run again. Returns how many there were.
    pub fn end_unfinished_turns(
        &self,
    ) -> impl Future<Output = anyhow::Result<u64>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let ended = sqlx::query(
                "UPDATE blank_core.turns SET status = 'stopped', activity = NULL, failure = 'restarted', ended_at = now() WHERE status IN ('queued', 'running')",
            )
            .execute(db.core())
            .await
            .context("end the unfinished turns")?;
            Ok(ended.rows_affected())
        })
    }

    /// The turns that are not over, and the last `finished` ones that are, oldest first.
    pub fn turns(
        &self,
        finished: u32,
    ) -> impl Future<Output = anyhow::Result<Vec<Turn>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let rows: Vec<TurnDbRow> = sqlx::query_as(
                "SELECT t.id, t.thread_id, t.status, t.activity, t.summary, t.failure, t.error \
                   FROM blank_core.turns t \
                   JOIN blank_core.threads th ON th.id = t.thread_id \
                  WHERE th.person = $2 \
                    AND (t.status IN ('queued', 'running') \
                         OR t.id IN (SELECT t2.id FROM blank_core.turns t2 \
                                       JOIN blank_core.threads th2 ON th2.id = t2.thread_id \
                                      WHERE th2.person = $2 AND t2.status NOT IN ('queued', 'running') \
                                      ORDER BY t2.id DESC LIMIT $1)) \
                  ORDER BY t.id",
            )
            .bind(i64::from(finished))
            .bind(db.person())
            .fetch_all(db.core())
            .await
            .context("read the turns")?;
            rows.into_iter().map(turn).collect()
        })
    }

    /// Remembers the AI's own name for a thread's conversation.
    pub fn name_thread(
        &self,
        thread: i64,
        session: String,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            sqlx::query("UPDATE blank_core.threads SET session = $2 WHERE id = $1")
                .bind(thread)
                .bind(&session)
                .execute(db.core())
                .await
                .context("name the thread")?;
            Ok(())
        })
    }
}
