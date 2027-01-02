use crate::Database;
use crate::org_schema::{self, SchemaItem};
use crate::sidebar::{self, Places};
use crate::workspace::{MOST_ROW_CHARS, ReadRows, cut_rows, trimmed_query};
use anyhow::Context;
use blank_core::{
    BoardPage, CalendarPage, History, ListPage, ListSummary, ListViewKind, Origin, Page,
    PageSummary, Sheet, SheetRef, TimelinePage, TodayItem,
};
use serde::{Deserialize, Serialize};
use sqlx::postgres::PgDatabaseError;
use sqlx::{AssertSqlSafe, PgConnection};

/// What is said to a change that writes into WhatsApp's tables and not through its functions.
pub const WHATSAPP_BY_HAND: &str = "Nothing is written into WhatsApp's tables by hand: use \
                                    whatsapp_do, which tells Meta too.";

/// Which screen a look shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Screen {
    /// What Today shows.
    Today,
    /// One list, by its id, shown as its columns unless `view` asks for its board, its
    /// calendar or its timeline. `month` is `YYYY-MM` for a calendar or timeline; `None`
    /// is this month for a calendar and the days around today for a timeline. `week` is
    /// any day of the week to show for a calendar; `None` shows the month.
    List {
        list: String,
        view: Option<ListViewKind>,
        month: Option<String>,
        week: Option<String>,
    },
    /// One sheet, by its kind and key.
    Sheet { kind: String, key: String },
    /// One page, by its id.
    Page { page: String },
}

/// What the top bar and the day show around a screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenWorkspace {
    /// The workspace's lists, in the order the top bar shows them.
    pub lists: Vec<ListSummary>,
    /// The workspace's pages, in the order the top bar shows them.
    pub pages: Vec<PageSummary>,
    /// The day as Today's title says it. `None` when it could not be read.
    pub day: Option<String>,
    /// The day as `YYYY-MM-DD`. `None` when it could not be read.
    pub date: Option<String>,
}

/// What the screen itself holds, as the views take it.
#[derive(Clone, Debug, PartialEq)]
pub enum ScreenView {
    Today(Vec<TodayItem>),
    List {
        summary: ListSummary,
        page: ListPage,
        board: Option<Box<BoardPage>>,
        calendar: Option<Box<CalendarPage>>,
        timeline: Option<Box<TimelinePage>>,
    },
    Sheet {
        sheet: Sheet,
        history: Option<History>,
    },
    Page(Page),
}

/// One screen as it is shown, with what the top bar shows around it.
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenContent {
    pub workspace: ScreenWorkspace,
    pub view: ScreenView,
}

/// Why a screen cannot be shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScreenProblem {
    /// There is no list with this id.
    UnknownList(String),
    /// There is no sheet of this kind with this key.
    UnknownSheet { kind: String, key: String },
    /// There is no page with this id.
    UnknownPage(String),
    /// The list has no board to show.
    NoBoard,
    /// The list has no calendar to show.
    NoCalendar,
    /// The list has no timeline to show.
    NoTimeline,
    /// The tried change could not be applied for the look.
    Trial(String),
}

impl ScreenProblem {
    /// One plain sentence that says why there is no picture.
    pub fn sentence(&self) -> String {
        let flat = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        match self {
            ScreenProblem::UnknownList(list) => {
                format!("There is no list named {} in this workspace.", flat(list))
            }
            ScreenProblem::UnknownSheet { kind, key } => format!(
                "There is no sheet of kind {} with key {} in this workspace.",
                flat(kind),
                flat(key)
            ),
            ScreenProblem::UnknownPage(page) => {
                format!("There is no page named {} in this workspace.", flat(page))
            }
            ScreenProblem::NoBoard => {
                "This list has no board. Give it one with \"show_as\": see the guide on lists."
                    .to_string()
            }
            ScreenProblem::NoCalendar => {
                "This list has no calendar. Give it one with \"show_as\": see the guide on lists."
                    .to_string()
            }
            ScreenProblem::NoTimeline => {
                "This list has no timeline. Give it one with \"show_as\": see the guide on lists."
                    .to_string()
            }
            ScreenProblem::Trial(why) => {
                let why = flat(why);
                let end = if why.ends_with(['.', '!', '?']) {
                    ""
                } else {
                    "."
                };
                format!("The tried change could not be shown: {why}{end}")
            }
        }
    }
}

/// What a change did to one thing in the org schema.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChangeKind {
    Added,
    Removed,
    Altered,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemaChange {
    pub change: ChangeKind,
    /// The same words as `SchemaItem::kind`: "table", "column", "index" and so on.
    pub kind: String,
    pub name: String,
    /// The definition before the change. `None` when the thing was added.
    pub before: Option<String>,
    /// The definition after the change. `None` when the thing was removed.
    pub after: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DryRunStep {
    /// The script that came before the change failed to run.
    Before,
    Up,
    Down,
}

/// What a trial says when one of its scripts altered the workspace role's settings.
pub(crate) const ROLE_SETTINGS_PROBLEM: &str =
    "A change cannot alter the settings of the workspace's role.";

/// A script the database refused to run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DryRunFailure {
    pub step: DryRunStep,
    pub message: String,
}

/// One query to run as one person inside a trial, after the change and its rows.
#[derive(Clone, PartialEq, Eq)]
pub struct DryRunCheck {
    /// The login the query runs as.
    pub as_login: String,
    /// One SELECT, or one INSERT, UPDATE or DELETE with RETURNING.
    pub sql: String,
}

/// What one check of a trial gave: its rows, or why Postgres refused it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CheckOutcome {
    Rows(ReadRows),
    Refused(String),
}

/// One check of a trial and what it gave.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckResult {
    /// The login the check ran as.
    pub as_login: String,
    /// What the check gave.
    pub outcome: CheckOutcome,
}

/// What happened when a change was tried inside a transaction that is always rolled back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DryRun {
    /// Set when the up or the down script failed.
    pub failure: Option<DryRunFailure>,
    /// What the up script adds, removes or alters.
    pub changes: Vec<SchemaChange>,
    /// What is still different after the down script. Empty when the structure is back.
    pub left_after_undo: Vec<SchemaChange>,
    /// Tables whose rows are not the same after the down script as before the up script.
    pub rows_not_restored: Vec<String>,
    /// Why the row changes that go with this change failed their trial, if they did.
    #[serde(default)]
    pub rows_failure: Option<String>,
    /// Why the example rows kept with this change failed their trial, if they did.
    #[serde(default)]
    pub examples_failure: Option<String>,
    /// True when the up or the down script altered the workspace role's settings.
    #[serde(default)]
    pub role_settings_altered: bool,
    /// What each check of the trial gave, in the order the checks were given. Empty when
    /// no check ran.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<CheckResult>,
}

impl DryRun {
    /// True when both scripts ran and undoing puts back both the structure and the rows.
    pub fn undo_restores(&self) -> bool {
        self.failure.is_none()
            && self.left_after_undo.is_empty()
            && self.rows_not_restored.is_empty()
    }

    /// Why this change must not be applied, or `None` when undoing it puts everything back.
    pub fn problem(&self) -> Option<String> {
        if let Some(failure) = &self.failure {
            return Some(match failure.step {
                DryRunStep::Before => {
                    format!("What was tried before no longer runs: {}", failure.message)
                }
                DryRunStep::Up => format!("The change could not run: {}", failure.message),
                DryRunStep::Down => format!("The undo could not run: {}", failure.message),
            });
        }
        if self.role_settings_altered {
            return Some(ROLE_SETTINGS_PROBLEM.to_string());
        }
        if !self.left_after_undo.is_empty() || !self.rows_not_restored.is_empty() {
            let mut parts: Vec<String> = self
                .left_after_undo
                .iter()
                .map(|change| format!("{} {}", change.kind, change.name))
                .collect();
            parts.extend(
                self.rows_not_restored
                    .iter()
                    .map(|table| format!("rows of {table}")),
            );
            return Some(format!(
                "Undoing this change would not put everything back: {}",
                parts.join(", ")
            ));
        }
        if let Some(why) = &self.rows_failure {
            return Some(format!("The row changes would not work: {why}"));
        }
        self.examples_failure
            .as_ref()
            .map(|why| format!("The example rows would not work: {why}"))
    }
}

/// Whether two comments hold the same settings, written in another way.
fn same_settings(before: &str, after: &str) -> bool {
    let before = blank_core::parse_json(before).filter(|settings| settings.is_object());
    before.is_some() && before == blank_core::parse_json(after)
}

/// Compares two org schema listings by `(kind, name)`.
pub(crate) fn compare(before: &[SchemaItem], after: &[SchemaItem]) -> Vec<SchemaChange> {
    use std::collections::{BTreeMap, BTreeSet};

    let before_map: BTreeMap<(&str, &str), &str> = before
        .iter()
        .map(|item| {
            (
                (item.kind.as_str(), item.name.as_str()),
                item.definition.as_str(),
            )
        })
        .collect();
    let after_map: BTreeMap<(&str, &str), &str> = after
        .iter()
        .map(|item| {
            (
                (item.kind.as_str(), item.name.as_str()),
                item.definition.as_str(),
            )
        })
        .collect();
    let keys: BTreeSet<(&str, &str)> = before_map.keys().chain(after_map.keys()).copied().collect();

    let mut changes = Vec::new();
    for (kind, name) in keys {
        match (before_map.get(&(kind, name)), after_map.get(&(kind, name))) {
            (None, Some(after_definition)) => changes.push(SchemaChange {
                change: ChangeKind::Added,
                kind: kind.to_string(),
                name: name.to_string(),
                before: None,
                after: Some((*after_definition).to_string()),
            }),
            (Some(before_definition), None) => changes.push(SchemaChange {
                change: ChangeKind::Removed,
                kind: kind.to_string(),
                name: name.to_string(),
                before: Some((*before_definition).to_string()),
                after: None,
            }),
            (Some(before_definition), Some(after_definition))
                if before_definition != after_definition
                    && !(kind == "comment"
                        && same_settings(before_definition, after_definition)) =>
            {
                changes.push(SchemaChange {
                    change: ChangeKind::Altered,
                    kind: kind.to_string(),
                    name: name.to_string(),
                    before: Some((*before_definition).to_string()),
                    after: Some((*after_definition).to_string()),
                });
            }
            _ => {}
        }
    }
    changes
}

pub(crate) enum ScriptOutcome {
    Ran,
    Refused(String),
}

/// Builds the message for a database error, adding its detail and hint when present.
pub(crate) fn refusal_message(database: &(dyn sqlx::error::DatabaseError + 'static)) -> String {
    let mut message = database.message().to_string();
    if let Some(pg) = database.try_downcast_ref::<PgDatabaseError>() {
        if let Some(detail) = pg.detail() {
            message.push_str(&format!("\nDetail: {detail}"));
        }
        if let Some(hint) = pg.hint() {
            message.push_str(&format!("\nHint: {hint}"));
        }
    }
    message
}

/// The opening words stored before a reason that one of the workspace's own rules raised.
/// `blank_core` strips it when it builds the words Today shows.
pub(crate) const RULE_REFUSAL_PREFIX: &str = "A rule of the workspace refused it: ";

/// How a refusal of row changes is told apart for a log line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RefusalKind {
    OutOfDate,
    Rule,
    Other,
}

impl RefusalKind {
    /// The short name a log line gives this kind.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::OutOfDate => "out_of_date",
            Self::Rule => "rule",
            Self::Other => "other",
        }
    }
}

/// A database refusal of row changes: its exact technical message and what a row keeps
/// for Today.
pub(crate) struct Refusal {
    /// The exact technical message, for the AI and the audit log.
    pub(crate) technical: String,
    /// The reason kept on the proposal row for Today.
    pub(crate) for_person: String,
    /// How the refusal is told apart for a log line.
    pub(crate) kind: RefusalKind,
}

/// Reads a database refusal of row changes. A message raised by one of the workspace's
/// own functions or triggers in schema `org` is marked with [`RULE_REFUSAL_PREFIX`];
/// every other refusal keeps its technical message.
pub(crate) fn refusal(database: &(dyn sqlx::error::DatabaseError + 'static)) -> Refusal {
    let technical = refusal_message(database);
    if let Some(message) = workspace_rule_message(database) {
        return Refusal {
            technical,
            for_person: format!("{RULE_REFUSAL_PREFIX}{message}"),
            kind: RefusalKind::Rule,
        };
    }
    let kind = if is_out_of_date(database, &technical) {
        RefusalKind::OutOfDate
    } else {
        RefusalKind::Other
    };
    Refusal {
        for_person: technical.clone(),
        technical,
        kind,
    }
}

/// The message a rule of the workspace raised, when the refusal came from a raised
/// exception in one of the workspace's own functions or triggers.
fn workspace_rule_message(database: &(dyn sqlx::error::DatabaseError + 'static)) -> Option<String> {
    let pg = database.try_downcast_ref::<PgDatabaseError>()?;
    if pg.routine() != Some("exec_stmt_raise") {
        return None;
    }
    let first = pg.r#where()?.lines().next()?.trim();
    let called = first.strip_prefix("PL/pgSQL function ")?;
    let name = called.split('(').next()?.trim();
    // On the workspace connection the search path is schema org, so a workspace
    // function is written without its schema, while Blank's own are `blank.<name>`.
    if name.is_empty() || name.starts_with("blank.") {
        return None;
    }
    Some(pg.message().to_string())
}

/// Whether a refusal says the row is out of date: what it would change has changed since
/// it was prepared, or what it refers to is gone.
fn is_out_of_date(database: &(dyn sqlx::error::DatabaseError + 'static), technical: &str) -> bool {
    if database.is_foreign_key_violation() {
        return true;
    }
    let line = technical
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    line.contains("has changed since")
        || line.starts_with("no row in ")
        || line.starts_with("there is no table ")
}

/// Runs a script of a structure change. One that writes into WhatsApp's tables is refused
/// after it ran, so the caller takes everything back as after any other refusal.
pub(crate) async fn run_script(
    conn: &mut PgConnection,
    script: &str,
) -> anyhow::Result<ScriptOutcome> {
    let before = whatsapp_stands(conn).await?;
    match sqlx::query("SELECT blank.run($1)")
        .bind(script)
        .execute(&mut *conn)
        .await
    {
        Ok(_) => {
            sqlx::query(crate::ENSURE_VIEWS).execute(&mut *conn).await?;
            if whatsapp_stands(conn).await? != before {
                return Ok(ScriptOutcome::Refused(WHATSAPP_BY_HAND.to_string()));
            }
            Ok(ScriptOutcome::Ran)
        }
        Err(sqlx::Error::Database(database)) => {
            Ok(ScriptOutcome::Refused(refusal_message(database.as_ref())))
        }
        Err(error) => Err(error.into()),
    }
}

/// WhatsApp's tables and what was written there so far, as one text to compare.
async fn whatsapp_stands(conn: &mut PgConnection) -> anyhow::Result<Option<String>> {
    sqlx::query_scalar("SELECT blank.whatsapp_stands()")
        .fetch_one(&mut *conn)
        .await
        .context("read how WhatsApp's tables stand")
}

/// The settings kept for role `org`, in every database and everywhere, as plain lines.
pub(crate) async fn role_settings(conn: &mut PgConnection) -> anyhow::Result<Vec<String>> {
    sqlx::query_scalar(
        "SELECT s.setdatabase::text || ':' || coalesce( \
             (SELECT string_agg(setting, ',' ORDER BY setting) \
                FROM unnest(s.setconfig) setting), '') \
         FROM pg_catalog.pg_db_role_setting s \
         WHERE s.setrole = 'org'::regrole \
         ORDER BY s.setdatabase",
    )
    .fetch_all(&mut *conn)
    .await
    .context("read the settings of the org role")
}

async fn row_fingerprints(conn: &mut PgConnection) -> anyhow::Result<Vec<(String, String)>> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT c.relname::text, blank.row_fingerprint(c.relname::text) \
         FROM pg_catalog.pg_class c \
         WHERE c.relnamespace = 'org'::regnamespace AND c.relkind IN ('r', 'p') \
           AND has_table_privilege(c.oid, 'SELECT')",
    )
    .fetch_all(&mut *conn)
    .await
    .context("read row fingerprints")?;
    Ok(rows)
}

fn tables_with_changed_rows(
    before: &[(String, String)],
    after: &[(String, String)],
) -> Vec<String> {
    use std::collections::BTreeMap;

    let after_map: BTreeMap<&str, &str> = after
        .iter()
        .map(|(table, fingerprint)| (table.as_str(), fingerprint.as_str()))
        .collect();
    let mut changed: Vec<String> = before
        .iter()
        .filter(|(table, fingerprint)| {
            after_map
                .get(table.as_str())
                .is_some_and(|after_fingerprint| *after_fingerprint != fingerprint.as_str())
        })
        .map(|(table, _)| table.clone())
        .collect();
    changed.sort();
    changed
}

/// Tries row changes on top of a structure change and keeps none of them. `None` when
/// they can be applied as the workspace stands, otherwise why they cannot.
async fn trial_rows(conn: &mut PgConnection, rows: &str) -> anyhow::Result<Option<String>> {
    sqlx::query("SAVEPOINT row_trial")
        .execute(&mut *conn)
        .await
        .context("start the row trial")?;
    let tried: Result<Option<String>, sqlx::Error> =
        sqlx::query_scalar("SELECT blank.try_changes($1::jsonb)")
            .bind(rows)
            .fetch_one(&mut *conn)
            .await;
    match tried {
        Ok(why) => {
            sqlx::query("RELEASE SAVEPOINT row_trial")
                .execute(&mut *conn)
                .await
                .context("end the row trial")?;
            Ok(why)
        }
        Err(sqlx::Error::Database(database)) => {
            sqlx::query("ROLLBACK TO SAVEPOINT row_trial")
                .execute(&mut *conn)
                .await
                .context("end the refused row trial")?;
            sqlx::query("RELEASE SAVEPOINT row_trial")
                .execute(&mut *conn)
                .await
                .context("end the refused row trial")?;
            Ok(Some(refusal_message(database.as_ref())))
        }
        Err(error) => Err(error).context("try the row changes"),
    }
}

/// Applies row changes inside a savepoint so they stay in place while checks run.
/// `None` when they can be applied as the workspace stands, otherwise why they cannot.
/// When `None` comes back the savepoint is still open, to be ended with `take_rows_back`.
async fn hold_rows(conn: &mut PgConnection, rows: &str) -> anyhow::Result<Option<String>> {
    sqlx::query("SAVEPOINT row_trial")
        .execute(&mut *conn)
        .await
        .context("start the row trial")?;
    match sqlx::query("SELECT blank.apply_changes($1::jsonb)")
        .bind(rows)
        .execute(&mut *conn)
        .await
    {
        Ok(_) => Ok(None),
        Err(sqlx::Error::Database(database)) => {
            sqlx::query("ROLLBACK TO SAVEPOINT row_trial")
                .execute(&mut *conn)
                .await
                .context("end the refused row trial")?;
            sqlx::query("RELEASE SAVEPOINT row_trial")
                .execute(&mut *conn)
                .await
                .context("end the refused row trial")?;
            Ok(Some(refusal_message(database.as_ref())))
        }
        Err(error) => Err(error).context("apply the tried row changes"),
    }
}

/// Ends the savepoint `hold_rows` opened, taking the tried rows back.
async fn take_rows_back(conn: &mut PgConnection) -> anyhow::Result<()> {
    sqlx::query("ROLLBACK TO SAVEPOINT row_trial")
        .execute(&mut *conn)
        .await
        .context("take back the tried row changes")?;
    sqlx::query("RELEASE SAVEPOINT row_trial")
        .execute(&mut *conn)
        .await
        .context("take back the tried row changes")?;
    Ok(())
}

/// How many rows one check of a trial gives at most.
const MOST_CHECK_ROWS: u32 = 20;

/// Runs the checks of a trial in order. Each check gets a savepoint of its own that is
/// always rolled back, so nothing it wrote and no login it switched to is left for the
/// next check or for the undo script.
async fn run_checks(
    conn: &mut PgConnection,
    checks: &[DryRunCheck],
) -> anyhow::Result<Vec<CheckResult>> {
    let mut results = Vec::with_capacity(checks.len());
    for check in checks {
        sqlx::query("SAVEPOINT check_trial")
            .execute(&mut *conn)
            .await
            .context("start a check trial")?;
        let outcome = one_check(conn, check).await;
        let rolled_back = async {
            sqlx::query("ROLLBACK TO SAVEPOINT check_trial")
                .execute(&mut *conn)
                .await
                .context("roll back a check trial")?;
            sqlx::query("RELEASE SAVEPOINT check_trial")
                .execute(&mut *conn)
                .await
                .context("end a check trial")?;
            Ok::<(), anyhow::Error>(())
        }
        .await;
        match (outcome, rolled_back) {
            (Ok(outcome), Ok(())) => results.push(CheckResult {
                as_login: check.as_login.clone(),
                outcome,
            }),
            (Err(error), _) => return Err(error),
            (Ok(_), Err(error)) => return Err(error),
        }
    }
    Ok(results)
}

/// Runs one check as its person and gives its rows, cut like a read's, or Postgres's
/// refusal.
async fn one_check(conn: &mut PgConnection, check: &DryRunCheck) -> anyhow::Result<CheckOutcome> {
    let switched: Result<String, sqlx::Error> =
        sqlx::query_scalar("SELECT set_config('role', $1, true)")
            .bind(&check.as_login)
            .fetch_one(&mut *conn)
            .await;
    match switched {
        Ok(_) => {}
        Err(sqlx::Error::Database(database)) => {
            return Ok(CheckOutcome::Refused(refusal_message(database.as_ref())));
        }
        Err(error) => return Err(error).context("switch to the person for a check"),
    }
    let asked = trimmed_query(&check.sql);
    let wrapped = format!(
        "WITH given AS ({asked}\n) SELECT left(row_to_json(given)::text, {}) \
         FROM given LIMIT $1",
        MOST_ROW_CHARS + 1
    );
    let read: Result<Vec<String>, sqlx::Error> = sqlx::query_scalar(AssertSqlSafe(wrapped))
        .bind(i64::from(MOST_CHECK_ROWS) + 1)
        .fetch_all(&mut *conn)
        .await;
    let mut rows = match read {
        Ok(rows) => rows,
        Err(sqlx::Error::Database(database)) => {
            return Ok(CheckOutcome::Refused(refusal_message(database.as_ref())));
        }
        Err(error) => return Err(error).context("run a check"),
    };
    let more = rows.len() > MOST_CHECK_ROWS as usize;
    rows.truncate(MOST_CHECK_ROWS as usize);
    let cut = cut_rows(&mut rows);
    Ok(CheckOutcome::Rows(ReadRows { rows, more, cut }))
}

pub(crate) async fn attempt(
    conn: &mut PgConnection,
    up: &str,
    down: &str,
    rows: Option<&str>,
    examples: Option<&str>,
) -> anyhow::Result<DryRun> {
    attempt_with_before(conn, None, up, down, rows, &[], examples).await
}

/// Adds the example rows after the row changes, as one list for a trial.
fn joined_row_changes(rows: Option<&str>, examples: &str) -> anyhow::Result<String> {
    let mut all: Vec<serde_json::Value> = Vec::new();
    if let Some(rows) = rows {
        let mut parsed: Vec<serde_json::Value> =
            serde_json::from_str(rows).context("read the row changes for the trial")?;
        all.append(&mut parsed);
    }
    let mut parsed: Vec<serde_json::Value> =
        serde_json::from_str(examples).context("read the example rows for the trial")?;
    all.append(&mut parsed);
    Ok(serde_json::Value::Array(all).to_string())
}

/// Tries a change, its row changes, its example rows and its checks inside a transaction
/// that is always rolled back. When `before` is given, it runs first and everything the
/// trial says is compared with how things stood after it.
async fn attempt_with_before(
    conn: &mut PgConnection,
    before: Option<&str>,
    up: &str,
    down: &str,
    rows: Option<&str>,
    checks: &[DryRunCheck],
    examples: Option<&str>,
) -> anyhow::Result<DryRun> {
    sqlx::query("SET LOCAL statement_timeout = '30s'")
        .execute(&mut *conn)
        .await
        .context("set the dry run statement timeout")?;

    if let Some(before) = before
        && let ScriptOutcome::Refused(message) = run_script(conn, before)
            .await
            .context("try what came before")?
    {
        return Ok(DryRun {
            failure: Some(DryRunFailure {
                step: DryRunStep::Before,
                message,
            }),
            changes: Vec::new(),
            left_after_undo: Vec::new(),
            rows_not_restored: Vec::new(),
            rows_failure: None,
            examples_failure: None,
            role_settings_altered: false,
            checks: Vec::new(),
        });
    }

    let settings_before = role_settings(conn).await?;
    let schema_before = org_schema::read(conn).await?;
    let rows_before = row_fingerprints(conn).await?;

    if let ScriptOutcome::Refused(message) =
        run_script(conn, up).await.context("try the up script")?
    {
        return Ok(DryRun {
            failure: Some(DryRunFailure {
                step: DryRunStep::Up,
                message,
            }),
            changes: Vec::new(),
            left_after_undo: Vec::new(),
            rows_not_restored: Vec::new(),
            rows_failure: None,
            examples_failure: None,
            role_settings_altered: false,
            checks: Vec::new(),
        });
    }
    let changed_by_up = role_settings(conn).await? != settings_before;
    let after_up = org_schema::read(conn).await?;
    let changes = compare(&schema_before, &after_up);
    let checks_see_rows = !checks.is_empty();
    let rows_failure = match rows {
        Some(rows) if checks_see_rows => hold_rows(conn, rows).await?,
        Some(rows) => trial_rows(conn, rows).await?,
        None => None,
    };
    let examples_failure = match (examples, &rows_failure) {
        (Some(examples), None) if checks.is_empty() => {
            let combined = joined_row_changes(rows, examples)?;
            trial_rows(conn, &combined).await?
        }
        (Some(examples), None) => trial_rows(conn, examples).await?,
        _ => None,
    };
    let check_results = match (&rows_failure, &examples_failure) {
        (None, None) => run_checks(conn, checks).await?,
        _ => Vec::new(),
    };
    if checks_see_rows && rows.is_some() && rows_failure.is_none() {
        take_rows_back(conn).await?;
    }

    if let ScriptOutcome::Refused(message) = run_script(conn, down)
        .await
        .context("try the down script")?
    {
        return Ok(DryRun {
            failure: Some(DryRunFailure {
                step: DryRunStep::Down,
                message,
            }),
            changes,
            left_after_undo: Vec::new(),
            rows_not_restored: Vec::new(),
            rows_failure,
            examples_failure,
            role_settings_altered: changed_by_up,
            checks: check_results,
        });
    }
    let changed_by_down = role_settings(conn).await? != settings_before;
    let after_down = org_schema::read(conn).await?;
    let left_after_undo = compare(&schema_before, &after_down);
    let rows_after = row_fingerprints(conn).await?;
    let rows_not_restored = tables_with_changed_rows(&rows_before, &rows_after);

    Ok(DryRun {
        failure: None,
        changes,
        left_after_undo,
        rows_not_restored,
        rows_failure,
        examples_failure,
        role_settings_altered: changed_by_up || changed_by_down,
        checks: check_results,
    })
}

/// Why undoing a change now would lose something. When it would not: where the change had
/// put the lists and pages in the sidebar.
///
/// Runs the down script and then the up script inside a savepoint that is always
/// rolled back. When that leaves the structure and every row as they are now, nothing
/// was put into what the change added, so undoing is safe. Moving a list in the sidebar
/// doesn't count. Call it inside a transaction.
pub(crate) async fn undo_loses(
    conn: &mut PgConnection,
    up: &str,
    down: &str,
) -> anyhow::Result<Result<Places, String>> {
    let settings_before = role_settings(conn).await?;
    let before = org_schema::read(conn).await?;
    let rows_before = row_fingerprints(conn).await?;

    sqlx::query("SAVEPOINT undo_check")
        .execute(&mut *conn)
        .await
        .context("start the undo check")?;

    let outcome: anyhow::Result<Result<Places, String>> = async {
        if let ScriptOutcome::Refused(message) =
            run_script(conn, down).await.context("try the down script")?
        {
            return Ok(Err(format!("The undo could not run: {message}")));
        }
        if role_settings(conn).await? != settings_before {
            return Ok(Err(ROLE_SETTINGS_PROBLEM.to_string()));
        }
        if let ScriptOutcome::Refused(message) =
            run_script(conn, up).await.context("try the up script again")?
        {
            return Ok(Err(format!(
                "Blank could not check that undoing this is safe: {message}"
            )));
        }
        let after = org_schema::read(conn).await?;
        if !compare(&before, &after).iter().all(sidebar::only_moved) {
            return Ok(Err(
                "Blank could not check that undoing this is safe: the structure did not come back the same"
                    .to_string(),
            ));
        }
        let rows_after = row_fingerprints(conn).await?;
        let lost = tables_with_changed_rows(&rows_before, &rows_after);
        if !lost.is_empty() {
            return Ok(Err(format!(
                "Undoing this change would lose rows added or changed since it was applied: {}",
                lost.join(", ")
            )));
        }
        sidebar::places(&mut *conn).await.map(Ok)
    }
    .await;

    let rollback = sqlx::query("ROLLBACK TO SAVEPOINT undo_check")
        .execute(&mut *conn)
        .await
        .context("end the undo check");
    match (outcome, rollback) {
        (Ok(verdict), Ok(_)) => Ok(verdict),
        (Err(error), _) => Err(error),
        (Ok(_), Err(error)) => Err(error),
    }
}

/// Tries a change inside a transaction that is always rolled back.
pub(crate) async fn check(
    db: &Database,
    up: &str,
    down: &str,
    rows: Option<&str>,
) -> anyhow::Result<DryRun> {
    check_with_checks(db, up, down, rows, &[]).await
}

/// Tries a change, its row changes and its example rows inside a transaction that is
/// always rolled back.
pub(crate) async fn check_with_examples(
    db: &Database,
    up: &str,
    down: &str,
    rows: Option<&str>,
    examples: Option<&str>,
) -> anyhow::Result<DryRun> {
    check_with_before(db, None, up, down, rows, &[], examples).await
}

/// Tries a change and the checks that go with it inside a transaction that is always
/// rolled back.
pub(crate) async fn check_with_checks(
    db: &Database,
    up: &str,
    down: &str,
    rows: Option<&str>,
    checks: &[DryRunCheck],
) -> anyhow::Result<DryRun> {
    check_with_before(db, None, up, down, rows, checks, None).await
}

/// Tries what came before, then a change, its rows, its example rows and its checks, and
/// its undo inside a transaction that is always rolled back. Everything the trial reports
/// is about the change and its undo alone, against how things stood after what came
/// before.
async fn check_with_before(
    db: &Database,
    before: Option<&str>,
    up: &str,
    down: &str,
    rows: Option<&str>,
    checks: &[DryRunCheck],
    examples: Option<&str>,
) -> anyhow::Result<DryRun> {
    let up = up.trim().to_string();
    let down = down.trim().to_string();
    if up.is_empty() {
        anyhow::bail!("the up script is empty");
    }
    if down.is_empty() {
        anyhow::bail!("the down script is empty");
    }
    let before = match before {
        Some(script) => {
            let script = script.trim().to_string();
            if script.is_empty() {
                anyhow::bail!("the script tried before is empty");
            }
            Some(script)
        }
        None => None,
    };

    let result: anyhow::Result<DryRun> = async {
        let _guard = db.inner.org_writes.lock().await;
        let mut conn = db.org().acquire().await.context("take an org connection")?;
        let result: anyhow::Result<DryRun> = async {
            let mut tx = sqlx::Connection::begin(&mut *conn)
                .await
                .context("begin the dry run transaction")?;
            sqlx::query("SET LOCAL statement_timeout = '30s'")
                .execute(&mut *tx)
                .await
                .context("set the dry run statement timeout")?;
            sqlx::query(
                "SELECT set_config('role', 'org', true) \
                 WHERE pg_has_role(session_user, 'org', 'SET')",
            )
            .execute(&mut *tx)
            .await
            .context("switch to org for the dry run")?;
            let sequences = match read_sequences(&mut tx).await {
                Ok(sequences) => sequences,
                Err(error) => {
                    let _ = tx.rollback().await;
                    return Err(error);
                }
            };
            let outcome = attempt_with_before(
                &mut tx,
                before.as_deref(),
                &up,
                &down,
                rows,
                checks,
                examples,
            )
            .await;
            let rollback = tx
                .rollback()
                .await
                .context("roll back the dry run transaction");
            let reset = if rollback.is_ok() {
                restore_sequences(&mut conn, &sequences).await
            } else {
                Ok(())
            };
            match (outcome, rollback, reset) {
                (Ok(dry_run), Ok(()), Ok(())) => Ok(dry_run),
                (Err(error), _, _) => Err(error),
                (Ok(_), Err(error), _) => Err(error),
                (Ok(_), Ok(()), Err(error)) => Err(error),
            }
        }
        .await;
        crate::close_quietly(conn).await;
        result
    }
    .await;
    result
}

impl Database {
    /// Tries a change inside a transaction that is always rolled back.
    pub fn dry_run(
        &self,
        up: impl Into<String>,
        down: impl Into<String>,
    ) -> impl Future<Output = anyhow::Result<DryRun>> + Send + 'static {
        let up = up.into();
        let down = down.into();
        let db = self.clone();
        self.run(async move { check(&db, &up, &down, None).await })
    }

    /// Tries a change and the row changes that go with it inside a transaction that is
    /// always rolled back.
    pub fn dry_run_with_rows(
        &self,
        up: impl Into<String>,
        down: impl Into<String>,
        rows: impl Into<String>,
    ) -> impl Future<Output = anyhow::Result<DryRun>> + Send + 'static {
        let up = up.into();
        let down = down.into();
        let rows = rows.into();
        let db = self.clone();
        self.run(async move { check(&db, &up, &down, Some(&rows)).await })
    }

    /// Tries a change, the row changes that go with it when given, and each check inside
    /// a transaction that is always rolled back. Checks run after up and the rows
    /// succeeded, and before down.
    pub fn dry_run_with_checks(
        &self,
        up: impl Into<String>,
        down: impl Into<String>,
        rows: Option<String>,
        checks: Vec<DryRunCheck>,
    ) -> impl Future<Output = anyhow::Result<DryRun>> + Send + 'static {
        let up = up.into();
        let down = down.into();
        let db = self.clone();
        self.run(async move { check_with_checks(&db, &up, &down, rows.as_deref(), &checks).await })
    }

    /// Tries what came before, then a change, the row changes that go with it when
    /// given and each check when given, then the change's undo inside a transaction
    /// that is always rolled back. Everything the trial reports is about the change and
    /// its undo alone, against how things stood after what came before.
    pub fn dry_run_with_before(
        &self,
        before: impl Into<String>,
        up: impl Into<String>,
        down: impl Into<String>,
        rows: Option<String>,
        checks: Option<Vec<DryRunCheck>>,
    ) -> impl Future<Output = anyhow::Result<DryRun>> + Send + 'static {
        let before = before.into();
        let up = up.into();
        let down = down.into();
        let checks = checks.unwrap_or_default();
        let db = self.clone();
        self.run(async move {
            check_with_before(
                &db,
                Some(&before),
                &up,
                &down,
                rows.as_deref(),
                &checks,
                None,
            )
            .await
        })
    }
}

/// Where every sequence in `org` stands before a trial.
async fn read_sequences(
    conn: &mut PgConnection,
) -> anyhow::Result<Vec<(String, Option<i64>, i64)>> {
    sqlx::query_as(
        "SELECT sequencename::text, last_value, start_value \
         FROM pg_catalog.pg_sequences WHERE schemaname = 'org'",
    )
    .fetch_all(&mut *conn)
    .await
    .context("read the sequences before the trial")
}

/// Puts the sequences of `org` that a trial used back where they stood before it, since a
/// sequence's number is not rolled back with the transaction that used it.
async fn restore_sequences(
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

/// How many rows of a list a picture reads at first.
const SCREEN_ROWS: u32 = 500;

/// How many lines of a record's history a picture reads at first.
const SCREEN_HISTORY: u32 = 20;

/// How many days the month `month` of `year` has.
fn month_length(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        _ => 28,
    }
}

/// The weekday of `day` in `month` of `year`, Monday as 0 through Sunday as 6.
fn weekday(year: i32, month: u32, day: u32) -> u32 {
    const OFFSETS: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if month < 3 { year - 1 } else { year };
    let sunday = (y + y / 4 - y / 100 + y / 400 + OFFSETS[(month - 1) as usize] + day as i32 - 1)
        .rem_euclid(7);
    ((sunday + 6) % 7) as u32
}

/// The first and last days, as `YYYY-MM-DD`, of the Monday-to-Sunday grid of the month
/// `month`, written `YYYY-MM`.
fn month_span(month: &str) -> Option<(String, String)> {
    let bytes = month.as_bytes();
    if bytes.len() != 7 || bytes[4] != b'-' {
        return None;
    }
    if bytes
        .iter()
        .enumerate()
        .any(|(at, byte)| at != 4 && !byte.is_ascii_digit())
    {
        return None;
    }
    let year = month[0..4].parse::<i32>().ok()?;
    let mon = month[5..7].parse::<u32>().ok()?;
    if year < 1 || !(1..=12).contains(&mon) {
        return None;
    }
    let length = month_length(year, mon);
    let offset = weekday(year, mon, 1);
    let weeks = (offset + length).div_ceil(7);
    let (start_year, start_month, start_day) = if offset == 0 {
        (year, mon, 1)
    } else {
        let (prev_year, prev_month) = if mon == 1 {
            (year - 1, 12)
        } else {
            (year, mon - 1)
        };
        (
            prev_year,
            prev_month,
            month_length(prev_year, prev_month) + 1 - offset,
        )
    };
    let end_index = weeks * 7 - offset;
    let (end_year, end_month, end_day) = if end_index <= length {
        (year, mon, end_index)
    } else {
        let (next_year, next_month) = if mon == 12 {
            (year + 1, 1)
        } else {
            (year, mon + 1)
        };
        (next_year, next_month, end_index - length)
    };
    Some((
        format!("{start_year:04}-{start_month:02}-{start_day:02}"),
        format!("{end_year:04}-{end_month:02}-{end_day:02}"),
    ))
}

/// How many days from 1 January 1970 to `year-month-day` in the Gregorian calendar.
fn day_number(year: i32, month: u32, day: u32) -> i64 {
    let month = i64::from(month);
    let year = if month <= 2 {
        i64::from(year) - 1
    } else {
        i64::from(year)
    };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The day `number` days from 1 January 1970, as its year, month and day.
fn day_of(number: i64) -> (i32, u32, u32) {
    let shifted = number + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_part = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_part + 2) / 5 + 1;
    let month = month_part + if month_part < 10 { 3 } else { -9 };
    (
        (year + if month <= 2 { 1 } else { 0 }) as i32,
        month as u32,
        day as u32,
    )
}

/// The first and last days, as `YYYY-MM-DD`, of the Monday-to-Sunday week that holds
/// `day`, written `YYYY-MM-DD`.
/// The seven days of the week that starts on `monday`, each as `YYYY-MM-DD`.
fn week_days(monday: &str) -> Vec<String> {
    let year = monday.get(0..4).and_then(|text| text.parse::<i32>().ok());
    let mon = monday.get(5..7).and_then(|text| text.parse::<u32>().ok());
    let date = monday.get(8..10).and_then(|text| text.parse::<u32>().ok());
    let (Some(year), Some(mon), Some(date)) = (year, mon, date) else {
        return Vec::new();
    };
    let number = day_number(year, mon, date);
    (0..7)
        .map(|step| {
            let (y, m, d) = day_of(number + step);
            format!("{y:04}-{m:02}-{d:02}")
        })
        .collect()
}

fn week_span(day: &str) -> Option<(String, String)> {
    let bytes = day.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    if bytes
        .iter()
        .enumerate()
        .any(|(at, byte)| at != 4 && at != 7 && !byte.is_ascii_digit())
    {
        return None;
    }
    let year = day[0..4].parse::<i32>().ok()?;
    let mon = day[5..7].parse::<u32>().ok()?;
    let date = day[8..10].parse::<u32>().ok()?;
    if year < 1 || !(1..=12).contains(&mon) || date == 0 || date > month_length(year, mon) {
        return None;
    }
    let number = day_number(year, mon, date);
    let offset = (number + 3).rem_euclid(7);
    let text = |(y, m, d): (i32, u32, u32)| format!("{y:04}-{m:02}-{d:02}");
    Some((
        text(day_of(number - offset)),
        text(day_of(number - offset + 6)),
    ))
}

/// Loads one screen on `conn`, as the person the workspace is open as sees it.
async fn load_screen(
    db: &Database,
    conn: &mut PgConnection,
    screen: &Screen,
) -> anyhow::Result<Result<ScreenContent, ScreenProblem>> {
    let lists = crate::lists::read_lists(&mut *conn).await?;
    let pages = crate::pages::read_pages(&mut *conn).await?;
    let (day, date) = match db.day_and_date().await {
        Ok((day, date)) => (Some(day), Some(date)),
        Err(error) => {
            tracing::warn!(reason = %format!("{error:#}"), "the day could not be read for a look");
            (None, None)
        }
    };
    let workspace = ScreenWorkspace {
        lists,
        pages,
        day,
        date,
    };
    let view = match screen {
        Screen::Today => ScreenView::Today(db.today().await?),
        Screen::List {
            list,
            view,
            month,
            week,
        } => {
            let Some(summary) = workspace
                .lists
                .iter()
                .find(|known| &known.id == list)
                .cloned()
            else {
                return Ok(Err(ScreenProblem::UnknownList(list.clone())));
            };
            let page = crate::lists::read_list_page(&mut *conn, list, None, SCREEN_ROWS, 0).await?;
            let mut board = None;
            let mut calendar = None;
            let mut timeline = None;
            match view {
                Some(ListViewKind::Board) => {
                    if page.views.board.is_none() {
                        return Ok(Err(ScreenProblem::NoBoard));
                    }
                    let narrow = crate::views::BoardNarrow {
                        list: list.clone(),
                        scope: None,
                        search: None,
                        filters: Vec::new(),
                        showing: Vec::new(),
                        include: Vec::new(),
                        more: None,
                    };
                    board = Some(Box::new(
                        crate::views::read_board(&mut *conn, &narrow).await?,
                    ));
                }
                Some(ListViewKind::Calendar) => {
                    if page.views.calendar.is_none() {
                        return Ok(Err(ScreenProblem::NoCalendar));
                    }
                    let (first, last) = match week {
                        Some(day) => week_span(day).context("read the calendar week for a look")?,
                        None => {
                            let month = match month {
                                Some(month) => month.clone(),
                                None => workspace
                                    .date
                                    .as_deref()
                                    .and_then(|date| date.get(..7))
                                    .unwrap_or("1970-01")
                                    .to_string(),
                            };
                            month_span(&month).context("read the calendar month for a look")?
                        }
                    };
                    // A week shows more of each day than a month does.
                    let showing = match week {
                        Some(_) => week_days(&first)
                            .into_iter()
                            .map(|day| crate::views::CalendarDayAsk {
                                day,
                                count: blank_core::CALENDAR_MORE_ITEMS,
                            })
                            .collect(),
                        None => Vec::new(),
                    };
                    let narrow = crate::views::CalendarNarrow {
                        list: list.clone(),
                        scope: None,
                        search: None,
                        filters: Vec::new(),
                        showing,
                        include: Vec::new(),
                        more: None,
                    };
                    calendar = Some(Box::new(
                        crate::views::read_calendar(&mut *conn, &narrow, first, last).await?,
                    ));
                }
                Some(ListViewKind::Timeline) => {
                    if page.views.timeline.is_none() {
                        return Ok(Err(ScreenProblem::NoTimeline));
                    }
                    let narrow = crate::views::ListNarrow {
                        list: list.clone(),
                        scope: None,
                        search: None,
                        filters: Vec::new(),
                    };
                    timeline = Some(Box::new(
                        crate::views::read_timeline(&mut *conn, &narrow, None, None, 0).await?,
                    ));
                }
                _ => {}
            }
            ScreenView::List {
                summary,
                page,
                board,
                calendar,
                timeline,
            }
        }
        Screen::Sheet { kind, key } => {
            let Some(mut sheet) = crate::sheets::read_sheet(&mut *conn, kind, key).await? else {
                return Ok(Err(ScreenProblem::UnknownSheet {
                    kind: kind.clone(),
                    key: key.clone(),
                }));
            };
            crate::sheets::add_memory(db, &mut sheet, kind, key).await?;
            let history = match &sheet.row {
                Some(row) => {
                    let from = Origin::Sheet {
                        at: SheetRef {
                            kind: kind.clone(),
                            key: key.clone(),
                        },
                    };
                    match db.history(from, row.clone(), SCREEN_HISTORY, 0).await {
                        Ok(history) => Some(history),
                        Err(error) => {
                            tracing::warn!(
                                reason = %format!("{error:#}"),
                                "the history could not be read for a look"
                            );
                            None
                        }
                    }
                }
                None => None,
            };
            ScreenView::Sheet { sheet, history }
        }
        Screen::Page { page } => {
            let Some(found) = crate::pages::read_page(&mut *conn, page).await? else {
                return Ok(Err(ScreenProblem::UnknownPage(page.clone())));
            };
            ScreenView::Page(found)
        }
    };
    Ok(Ok(ScreenContent { workspace, view }))
}

/// Runs `work` inside a transaction that is always rolled back, after applying `up` and
/// then the row changes `rows` when given. Nothing is kept, the sequences are put back and
/// the workspace's write lock is held while it runs. The inner error says why the change
/// or its rows could not be applied.
pub(crate) async fn in_trial<T>(
    db: &Database,
    up: &str,
    rows: Option<&str>,
    work: impl AsyncFnOnce(&mut PgConnection) -> anyhow::Result<T>,
) -> anyhow::Result<Result<T, String>> {
    let _guard = db.inner.org_writes.lock().await;
    let mut conn = db.org().acquire().await.context("take an org connection")?;
    let result: anyhow::Result<Result<T, String>> = async {
        let mut tx = sqlx::Connection::begin(&mut *conn)
            .await
            .context("begin the trial transaction")?;
        sqlx::query("SET LOCAL statement_timeout = '30s'")
            .execute(&mut *tx)
            .await
            .context("set the trial statement timeout")?;
        sqlx::query("SET LOCAL jit = off")
            .execute(&mut *tx)
            .await
            .context("turn just-in-time compiling off for the trial")?;
        sqlx::query(
            "SELECT set_config('role', 'org', true) \
             WHERE pg_has_role(session_user, 'org', 'SET')",
        )
        .execute(&mut *tx)
        .await
        .context("switch to org for the trial")?;
        let sequences = match read_sequences(&mut tx).await {
            Ok(sequences) => sequences,
            Err(error) => {
                let _ = tx.rollback().await;
                return Err(error);
            }
        };
        let outcome: anyhow::Result<Result<T, String>> = async {
            if let ScriptOutcome::Refused(message) = run_script(&mut tx, up)
                .await
                .context("try the up script for a trial")?
            {
                return Ok(Err(format!("The change could not run: {message}")));
            }
            if let Some(rows) = rows {
                match sqlx::query("SELECT blank.apply_changes($1::jsonb)")
                    .bind(rows)
                    .execute(&mut *tx)
                    .await
                {
                    Ok(_) => {}
                    Err(sqlx::Error::Database(database)) => {
                        return Ok(Err(format!(
                            "The row changes would not work: {}",
                            refusal_message(database.as_ref())
                        )));
                    }
                    Err(error) => {
                        return Err(error).context("apply the tried row changes for a trial");
                    }
                }
            }
            let value = work(&mut tx).await?;
            Ok(Ok(value))
        }
        .await;
        let rollback = tx.rollback().await.context("roll back the trial");
        let reset = if rollback.is_ok() {
            restore_sequences(&mut conn, &sequences).await
        } else {
            Ok(())
        };
        match (outcome, rollback, reset) {
            (Ok(value), Ok(()), Ok(())) => Ok(value),
            (Err(error), _, _) => Err(error),
            (Ok(_), Err(error), _) => Err(error),
            (Ok(_), Ok(()), Err(error)) => Err(error),
        }
    }
    .await;
    crate::close_quietly(conn).await;
    result
}

impl Database {
    /// Loads what one screen would show after `up` and its row `rows` are applied inside a
    /// transaction that is always rolled back. Nothing is kept, and the workspace's write
    /// lock is held while it runs.
    pub fn screen_in_trial(
        &self,
        up: impl Into<String>,
        rows: Option<String>,
        screen: Screen,
    ) -> impl Future<Output = anyhow::Result<Result<ScreenContent, ScreenProblem>>> + Send + 'static
    {
        let up = up.into();
        let db = self.clone();
        self.run(async move {
            let loaded = in_trial(&db, &up, rows.as_deref(), async |conn| {
                load_screen(&db, conn, &screen).await
            })
            .await?;
            Ok(match loaded {
                Ok(Ok(content)) => Ok(content),
                Ok(Err(problem)) => Err(problem),
                Err(reason) => Err(ScreenProblem::Trial(reason)),
            })
        })
    }

    /// Loads what one screen shows, as the person the workspace is open as sees it.
    pub fn screen(
        &self,
        screen: Screen,
    ) -> impl Future<Output = anyhow::Result<Result<ScreenContent, ScreenProblem>>> + Send + 'static
    {
        let db = self.clone();
        self.run(async move {
            crate::lists::read_only(&db, async |conn| {
                load_screen(&db, &mut *conn, &screen).await
            })
            .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: &str, name: &str, definition: &str) -> SchemaItem {
        SchemaItem {
            kind: kind.to_string(),
            name: name.to_string(),
            definition: definition.to_string(),
        }
    }

    #[test]
    fn compare_reports_added_removed_and_altered() {
        let before = vec![
            item("table", "customers", ""),
            item("column", "customers.email", "text"),
            item("column", "customers.old", "text"),
        ];
        let after = vec![
            item("table", "customers", ""),
            item("column", "customers.email", "text not null"),
            item("column", "customers.new", "integer"),
        ];

        let changes = compare(&before, &after);
        assert_eq!(
            changes,
            vec![
                SchemaChange {
                    change: ChangeKind::Altered,
                    kind: "column".to_string(),
                    name: "customers.email".to_string(),
                    before: Some("text".to_string()),
                    after: Some("text not null".to_string()),
                },
                SchemaChange {
                    change: ChangeKind::Added,
                    kind: "column".to_string(),
                    name: "customers.new".to_string(),
                    before: None,
                    after: Some("integer".to_string()),
                },
                SchemaChange {
                    change: ChangeKind::Removed,
                    kind: "column".to_string(),
                    name: "customers.old".to_string(),
                    before: Some("text".to_string()),
                    after: None,
                },
            ]
        );
    }
}
