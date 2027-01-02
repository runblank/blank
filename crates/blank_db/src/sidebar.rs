//! The groups of the sidebar: reading them for what a person may see, and moving a list or
//! a page for everybody.

use crate::Database;
use crate::dry_run;
use crate::dry_run::SchemaChange;
use anyhow::Context;
use blank_core::{ListSummary, PageSummary, Place, parse_json};
use sqlx::PgConnection;
use std::collections::HashMap;

type SidebarRow = (bool, String, String, Option<String>, Option<i64>);

/// How moving a list or a page in the sidebar went.
pub struct SidebarMoved {
    /// True when it was moved.
    pub done: bool,
    /// One plain sentence for the person when it was refused.
    pub refusal: Option<String>,
    /// Whether anything was written.
    pub changed: bool,
}

/// The lists and pages a person may see, with only what the sidebar sorts by.
pub(crate) async fn read_sidebar(
    conn: &mut PgConnection,
) -> anyhow::Result<(Vec<ListSummary>, Vec<PageSummary>)> {
    let rows: Vec<SidebarRow> =
        sqlx::query_as("SELECT page, id, name, in_group, place FROM blank.sidebar()")
            .fetch_all(&mut *conn)
            .await
            .context("read the sidebar")?;
    let (mut lists, mut pages) = (Vec::new(), Vec::new());
    for (page, id, name, group, order) in rows {
        if page {
            pages.push(PageSummary {
                id,
                name,
                group,
                order,
            });
        } else {
            lists.push(ListSummary {
                id,
                name,
                group,
                order,
                ..ListSummary::default()
            });
        }
    }
    Ok((lists, pages))
}

/// The group and the number of each list and page, by whether it is a page and by its id.
pub(crate) type Places = HashMap<(bool, String), (Option<String>, Option<i64>)>;

/// Where the lists and pages stand now.
pub(crate) async fn places(conn: &mut PgConnection) -> anyhow::Result<Places> {
    let rows: Vec<SidebarRow> =
        sqlx::query_as("SELECT page, id, name, in_group, place FROM blank.sidebar()")
            .fetch_all(&mut *conn)
            .await
            .context("read where the lists and pages stand")?;
    let rows = rows.into_iter();
    Ok(rows
        .map(|(page, id, _, group, order)| ((page, id), (group, order)))
        .collect())
}

/// Leaves lists and pages where a person put them, after a script that writes their
/// comments but doesn't move them. `now` is where they stood before the script, `known`
/// where they stand for whoever wrote it. What the script itself moves stays moved.
pub(crate) async fn keep_places(
    conn: &mut PgConnection,
    now: &Places,
    known: &Places,
) -> anyhow::Result<()> {
    let after = places(&mut *conn).await?;
    let moves = after.iter().filter_map(|(what, stands)| {
        let stood = now.get(what)?;
        let moves = known.get(what) == Some(stands) && stood != stands;
        moves.then(|| {
            serde_json::json!({
                "page": what.0, "id": what.1, "group": stood.0, "order": stood.1,
            })
        })
    });
    let moves: Vec<serde_json::Value> = moves.collect();
    if moves.is_empty() {
        return Ok(());
    }
    sqlx::query("SELECT blank.arrange_sidebar($1::jsonb)")
        .bind(serde_json::Value::Array(moves).to_string())
        .execute(&mut *conn)
        .await
        .context("leave the lists and pages where they stood")?;
    Ok(())
}

/// Whether a comment differs only in where its list or page stands in the sidebar.
pub(crate) fn only_moved(change: &SchemaChange) -> bool {
    let rest = |said: &Option<String>| {
        let mut said = said.as_deref().and_then(parse_json)?;
        let key = ["list", "page"]
            .into_iter()
            .find(|key| said[key].is_object())?;
        let settings = said[key].as_object_mut()?;
        settings.remove("group");
        settings.remove("order");
        Some(said)
    };
    change.kind == "comment"
        && rest(&change.before).is_some_and(|before| Some(before) == rest(&change.after))
}

impl Database {
    /// Whether this person may move lists and pages in the sidebar: whether Postgres lets
    /// them change the comment of each one they see.
    pub fn may_arrange_sidebar(
        &self,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            sqlx::query_scalar("SELECT coalesce(bool_and(movable), false) FROM blank.sidebar()")
                .fetch_one(db.org())
                .await
                .context("read whether the person may arrange the sidebar")
        })
    }

    /// Moves a list or a page to `group`, in front of `before` or to its end, as this
    /// person and in one transaction. Only the group and the number in the comments change.
    pub fn move_in_sidebar(
        &self,
        what: Place,
        group: Option<String>,
        before: Option<Place>,
    ) -> impl Future<Output = anyhow::Result<SidebarMoved>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            // One move after the other: each starts from what the one before it left.
            let _guard = db.inner.org_writes.lock().await;
            let mut conn = db.org().acquire().await.context("take an org connection")?;
            let result = async {
                let mut tx = sqlx::Connection::begin(&mut *conn)
                    .await
                    .context("begin moving in the sidebar")?;
                sqlx::query("SET LOCAL statement_timeout = '10s'")
                    .execute(&mut *tx)
                    .await
                    .context("set the timeout of the move")?;
                let moved = move_in_tx(&mut tx, &what, group.as_deref(), before.as_ref()).await?;
                if moved.done && moved.changed {
                    tx.commit().await.context("commit the move")?;
                } else {
                    tx.rollback().await.context("roll back the move")?;
                }
                Ok(moved)
            }
            .await;
            crate::close_quietly(conn).await;
            result
        })
    }
}

async fn move_in_tx(
    conn: &mut PgConnection,
    what: &Place,
    group: Option<&str>,
    before: Option<&Place>,
) -> anyhow::Result<SidebarMoved> {
    let refused = |sentence: &str| SidebarMoved {
        done: false,
        refusal: Some(sentence.to_string()),
        changed: false,
    };
    let (lists, pages) = read_sidebar(&mut *conn).await?;
    let Some(moved) = blank_core::move_in_sidebar(&lists, &pages, what, group, before) else {
        return Ok(refused(crate::NOT_SAVED));
    };
    let moves = moved.changes.iter().filter_map(|change| {
        let (page, id) = match &change.place {
            Place::Page(id) => (true, id),
            Place::List(id) => (false, id),
            _ => return None,
        };
        Some(serde_json::json!({
            "page": page, "id": id, "group": change.group, "order": change.order,
        }))
    });
    let moves: Vec<serde_json::Value> = moves.collect();
    let changed = !moves.is_empty();
    let written = sqlx::query("SELECT blank.arrange_sidebar($1::jsonb)")
        .bind(serde_json::Value::Array(moves).to_string())
        .execute(&mut *conn)
        .await;
    match written {
        Ok(_) => Ok(SidebarMoved {
            done: true,
            refusal: None,
            changed,
        }),
        Err(sqlx::Error::Database(database)) if database.code().as_deref() == Some("42501") => {
            Ok(refused(crate::NOT_ALLOWED))
        }
        Err(sqlx::Error::Database(database)) => {
            tracing::warn!(
                reason = %dry_run::refusal_message(database.as_ref()),
                "the sidebar could not be changed"
            );
            Ok(refused(crate::NOT_SAVED))
        }
        Err(error) => Err(error).context("write the move"),
    }
}
