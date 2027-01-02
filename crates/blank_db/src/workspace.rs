use crate::Database;
use crate::dry_run::{self, refusal_message};
use crate::lists::read_only;
use anyhow::Context;
use blank_core::{ListSummary, PageSummary, Place, sidebar_groups};
use serde::{Deserialize, Serialize};
use sqlx::{AssertSqlSafe, PgConnection};

/// The most rows one read gives.
pub const MOST_READ_ROWS: u32 = 500;

/// The most characters of one row a read gives. A longer row is cut.
pub(crate) const MOST_ROW_CHARS: usize = 20_000;

/// The rows a read gave.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadRows {
    /// One JSON object for each row, as text, with the columns in the order the query
    /// names them.
    pub rows: Vec<String>,
    /// Whether the query has more rows than were asked for.
    pub more: bool,
    /// Whether a row was too long and was cut. A cut row is not whole JSON.
    pub cut: bool,
}

/// What became of a read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadOutcome {
    Rows(ReadRows),
    /// The database refused the query, and this is why. Nothing was read.
    Refused(String),
}

/// Reads the workspace in words on `conn`, with the sidebar at its end.
async fn read_map(conn: &mut PgConnection) -> anyhow::Result<String> {
    let map: String = sqlx::query_scalar("SELECT blank.workspace()")
        .fetch_one(&mut *conn)
        .await
        .context("read the workspace's map")?;
    let (lists, pages) = crate::sidebar::read_sidebar(conn).await?;
    Ok(map + &sidebar_text(&lists, &pages))
}

/// The sidebar in words: each group with its lists and pages, the number that places each
/// and what it is called in the workspace.
fn sidebar_text(lists: &[ListSummary], pages: &[PageSummary]) -> String {
    let mut text = "\nSidebar, from the top\n".to_string();
    for group in sidebar_groups(lists, pages) {
        let name = group.name.as_deref().unwrap_or("(without a group)");
        text += &format!("\n{name}\n");
        for place in group.places {
            let found = match &place {
                Place::List(id) => (lists.iter().find(|list| list.id == *id))
                    .map(|list| (&list.name, format!("list {id}"), list.order)),
                Place::Page(id) => (pages.iter().find(|page| page.id == *id))
                    .map(|page| (&page.name, format!("page {id}"), page.order)),
                _ => None,
            };
            if let Some((name, what, order)) = found {
                let order = order.map(|order| format!(", order {order}"));
                text += &format!("  {name}: {what}{}\n", order.unwrap_or_default());
            }
        }
    }
    if lists.is_empty() && pages.is_empty() {
        text += "\n(none)\n";
    }
    text
}

impl Database {
    /// The workspace in words: its tables, types, lists and sheets, the facts it handles,
    /// and its other functions and views.
    pub fn workspace_map(&self) -> impl Future<Output = anyhow::Result<String>> + Send + 'static {
        let db = self.clone();
        self.run(async move { read_only(&db, async |conn| read_map(&mut *conn).await).await })
    }

    /// The workspace in words as it would be with `up` and the row changes `rows` applied,
    /// inside a transaction that is always rolled back. The inner error says why the change
    /// or its rows could not be applied.
    pub fn workspace_map_in_trial(
        &self,
        up: impl Into<String>,
        rows: Option<String>,
    ) -> impl Future<Output = anyhow::Result<Result<String, String>>> + Send + 'static {
        let up = up.into();
        let db = self.clone();
        self.run(async move {
            dry_run::in_trial(&db, &up, rows.as_deref(), async |conn| {
                read_map(&mut *conn).await
            })
            .await
        })
    }

    /// Everything about the things in the workspace that have this name, as the statements
    /// that make them. `None` when the workspace has nothing with this name.
    pub fn workspace_item(
        &self,
        name: impl Into<String>,
    ) -> impl Future<Output = anyhow::Result<Option<String>>> + Send + 'static {
        let name = name.into();
        let db = self.clone();
        self.run(async move {
            read_only(&db, async |conn| {
                let item: Option<String> = sqlx::query_scalar("SELECT blank.workspace_item($1)")
                    .bind(&name)
                    .fetch_one(&mut *conn)
                    .await
                    .context("read a thing of the workspace by name")?;
                Ok(item)
            })
            .await
        })
    }

    /// Everything about the things in the workspace that have this name, as they would be
    /// with `up` and the row changes `rows` applied inside a transaction that is always
    /// rolled back. The inner error says why the change or its rows could not be applied.
    pub fn workspace_item_in_trial(
        &self,
        name: impl Into<String>,
        up: impl Into<String>,
        rows: Option<String>,
    ) -> impl Future<Output = anyhow::Result<Result<Option<String>, String>>> + Send + 'static {
        let name = name.into();
        let up = up.into();
        let db = self.clone();
        self.run(async move {
            dry_run::in_trial(&db, &up, rows.as_deref(), async |conn| {
                let item: Option<String> = sqlx::query_scalar("SELECT blank.workspace_item($1)")
                    .bind(&name)
                    .fetch_one(&mut *conn)
                    .await
                    .context("read a thing of the workspace by name in the trial")?;
                Ok(item)
            })
            .await
        })
    }

    /// Runs one query that reads the workspace, as `as_login` when given and as the
    /// session's own role otherwise, inside a read-only transaction, and gives at most
    /// `limit` of its rows. The query is whatever an AI wrote, so it can only read: one
    /// that would change something is refused, and so is a switch Postgres refuses.
    pub fn read_rows(
        &self,
        sql: impl Into<String>,
        limit: u32,
        as_login: Option<String>,
    ) -> impl Future<Output = anyhow::Result<ReadOutcome>> + Send + 'static {
        let sql = sql.into();
        let db = self.clone();
        self.run(async move {
            let limit = limit.clamp(1, MOST_READ_ROWS);
            let asked = trimmed_query(&sql).to_string();
            let wrapped = format!(
                "SELECT left(row_to_json(q)::text, {}) \
                 FROM (SELECT * FROM ({asked}\n) AS given LIMIT $1) AS q",
                MOST_ROW_CHARS + 1
            );
            read_only(&db, async |conn| {
                if let Some(login) = &as_login {
                    let switched: Result<String, sqlx::Error> =
                        sqlx::query_scalar("SELECT set_config('role', $1, true)")
                            .bind(login)
                            .fetch_one(&mut *conn)
                            .await;
                    match switched {
                        Ok(_) => {}
                        Err(sqlx::Error::Database(database)) => {
                            return Ok(ReadOutcome::Refused(refusal_message(database.as_ref())));
                        }
                        Err(error) => return Err(error).context("switch to the person for a read"),
                    }
                }
                // The limit is bound, so the statement is prepared, and a prepared
                // statement is never more than one command.
                let read: Result<Vec<String>, sqlx::Error> =
                    sqlx::query_scalar(AssertSqlSafe(wrapped))
                        .bind(i64::from(limit) + 1)
                        .fetch_all(&mut *conn)
                        .await;
                let mut rows = match read {
                    Ok(rows) => rows,
                    Err(sqlx::Error::Database(database)) => {
                        return Ok(ReadOutcome::Refused(refusal_message(database.as_ref())));
                    }
                    Err(error) => return Err(error).context("read rows of the workspace"),
                };
                let most = limit as usize;
                let more = rows.len() > most;
                rows.truncate(most);
                let cut = cut_rows(&mut rows);
                Ok(ReadOutcome::Rows(ReadRows { rows, more, cut }))
            })
            .await
        })
    }

    /// The tables in `org` once `up` has run, inside a transaction that is always rolled
    /// back. The inner error says why the change could not run.
    pub fn org_tables_in_trial(
        &self,
        up: impl Into<String>,
    ) -> impl Future<Output = anyhow::Result<Result<Vec<String>, String>>> + Send + 'static {
        let up = up.into();
        let db = self.clone();
        self.run(async move {
            dry_run::in_trial(&db, &up, None, async |conn| {
                let tables: Vec<String> = sqlx::query_scalar(
                    "SELECT c.relname::text FROM pg_catalog.pg_class c \
                     WHERE c.relnamespace = 'org'::regnamespace AND c.relkind IN ('r', 'p') \
                     ORDER BY c.relname",
                )
                .fetch_all(&mut *conn)
                .await
                .context("read the tables of the workspace in the trial")?;
                Ok(tables)
            })
            .await
        })
    }

    /// Runs one query that reads the workspace as it would be with `up` and the row changes
    /// `rows` applied, inside a transaction that is always rolled back. The inner error
    /// says why the change or its rows could not be applied.
    pub fn read_rows_in_trial(
        &self,
        up: impl Into<String>,
        rows: Option<String>,
        sql: impl Into<String>,
        limit: u32,
        as_login: Option<String>,
    ) -> impl Future<Output = anyhow::Result<Result<ReadOutcome, String>>> + Send + 'static {
        let up = up.into();
        let sql = sql.into();
        let db = self.clone();
        self.run(async move {
            let limit = limit.clamp(1, MOST_READ_ROWS);
            let asked = trimmed_query(&sql).to_string();
            let wrapped = format!(
                "SELECT left(row_to_json(q)::text, {}) \
                 FROM (SELECT * FROM ({asked}\n) AS given LIMIT $1) AS q",
                MOST_ROW_CHARS + 1
            );
            dry_run::in_trial(&db, &up, rows.as_deref(), async |conn| {
                sqlx::query("SET LOCAL transaction_read_only = on")
                    .execute(&mut *conn)
                    .await
                    .context("make the read of the trial read only")?;
                if let Some(login) = &as_login {
                    let switched: Result<String, sqlx::Error> =
                        sqlx::query_scalar("SELECT set_config('role', $1, true)")
                            .bind(login)
                            .fetch_one(&mut *conn)
                            .await;
                    match switched {
                        Ok(_) => {}
                        Err(sqlx::Error::Database(database)) => {
                            return Ok(ReadOutcome::Refused(refusal_message(database.as_ref())));
                        }
                        Err(error) => {
                            return Err(error).context("switch to the person for a read");
                        }
                    }
                }
                let read: Result<Vec<String>, sqlx::Error> =
                    sqlx::query_scalar(AssertSqlSafe(wrapped))
                        .bind(i64::from(limit) + 1)
                        .fetch_all(&mut *conn)
                        .await;
                let mut rows = match read {
                    Ok(rows) => rows,
                    Err(sqlx::Error::Database(database)) => {
                        return Ok(ReadOutcome::Refused(refusal_message(database.as_ref())));
                    }
                    Err(error) => {
                        return Err(error).context("read rows of the workspace in a trial");
                    }
                };
                let most = limit as usize;
                let more = rows.len() > most;
                rows.truncate(most);
                let cut = cut_rows(&mut rows);
                Ok(ReadOutcome::Rows(ReadRows { rows, more, cut }))
            })
            .await
        })
    }
}

/// A query with the semicolons and spaces at its end taken off, so it can be put inside
/// a wrapper of Blank's own. A trailing comment is left for the newline after it.
pub(crate) fn trimmed_query(sql: &str) -> &str {
    sql.trim_end_matches(|c: char| c == ';' || c.is_whitespace())
}

/// Cuts each row to the most characters a read gives. Gives whether any row was cut.
pub(crate) fn cut_rows(rows: &mut [String]) -> bool {
    let mut cut = false;
    for row in rows {
        if let Some((end, _)) = row.char_indices().nth(MOST_ROW_CHARS) {
            row.truncate(end);
            cut = true;
        }
    }
    cut
}
