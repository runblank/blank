//! The groups of the sidebar: reading them for what a person may see, and moving a list or
//! a page for everybody.

use crate::Database;
use crate::dry_run;
use anyhow::Context;
use blank_core::{ListSummary, PageSummary, Place};
use sqlx::PgConnection;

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
