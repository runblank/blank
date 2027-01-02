use crate::Database;
use crate::lists::read_only;
use crate::sheets::sheet_kinds;
use anyhow::Context;
use blank_core::{Page, PageSummary};
use sqlx::PgConnection;

/// Reads the workspace's pages, in the order the top bar shows them, on `conn`.
pub(crate) async fn read_pages(conn: &mut PgConnection) -> anyhow::Result<Vec<PageSummary>> {
    let rows: Vec<(String, String, Option<String>, Option<i64>)> = sqlx::query_as(
        "SELECT p.id, p.name, b.in_group, b.place \
           FROM blank.pages() WITH ORDINALITY AS p(id, name, number) \
           LEFT JOIN blank.sidebar() b ON b.id = p.id AND b.page \
          ORDER BY p.number",
    )
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, name, group, order)| PageSummary {
            id,
            name,
            group,
            order,
        })
        .collect())
}

/// Reads one page of blocks on `conn`. `None` when there is no such page, its function
/// raises an error or runs out of time, or what it returned is not an object with a list
/// of `"rows"`.
pub(crate) async fn read_page(conn: &mut PgConnection, id: &str) -> anyhow::Result<Option<Page>> {
    let exists: bool = sqlx::query_scalar("SELECT blank.has_page($1)")
        .bind(id)
        .fetch_one(&mut *conn)
        .await?;
    if !exists {
        return Ok(None);
    }
    let built: Option<String> = match sqlx::query_scalar("SELECT blank.page($1)::text")
        .bind(id)
        .fetch_one(&mut *conn)
        .await
    {
        Ok(built) => built,
        Err(_) => {
            tracing::warn!(page = %id, "a page could not be read");
            return Ok(None);
        }
    };
    let Some(mut page) = built.as_deref().and_then(Page::from_json) else {
        return Ok(None);
    };
    let kinds = sheet_kinds(&mut *conn).await?;
    let lists: Vec<String> = sqlx::query_scalar("SELECT id FROM blank.list_ids()")
        .fetch_all(&mut *conn)
        .await?;
    page.keep_links_to(&kinds, &lists);
    Ok(Some(page))
}

impl Database {
    /// The workspace's pages, in the order the top bar shows them.
    pub fn pages(&self) -> impl Future<Output = anyhow::Result<Vec<PageSummary>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            read_only(&db, async |conn| read_pages(&mut *conn).await)
                .await
                .context("read the pages")
        })
    }

    /// One page of blocks. `None` when there is no such page, its function raises an
    /// error or runs out of time, or what it returned is not an object with a list of
    /// `"rows"`.
    pub fn page(
        &self,
        id: impl Into<String>,
    ) -> impl Future<Output = anyhow::Result<Option<Page>>> + Send + 'static {
        let id = id.into();
        let db = self.clone();
        self.run(async move {
            read_only(&db, async |conn| read_page(&mut *conn, &id).await)
                .await
                .context("read the page")
        })
    }
}
