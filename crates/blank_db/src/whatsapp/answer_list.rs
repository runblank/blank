//! The owner's own list that the answers of a flow become rows of.

use anyhow::Context;
use sqlx::PgConnection;

use super::{WhatsAppBy, answer_person::only_answered, read};
use crate::Database;

/// One of the owner's lists, with the columns it shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhatsAppAnswerList {
    /// Stays the same when the list is renamed.
    pub id: String,
    pub name: String,
    pub columns: Vec<String>,
    /// Those of its columns that an answer can be written into.
    pub written: Vec<String>,
    /// Those that a new row must have and that only an answer can fill.
    pub needed: Vec<String>,
    /// Its settings let somebody add a row.
    pub takes_rows: bool,
}

/// The list with this id, or the one with this name when no list has the id.
pub(super) async fn answer_list(
    conn: &mut PgConnection,
    id: Option<&str>,
    name: &str,
) -> anyhow::Result<Option<WhatsAppAnswerList>> {
    let found: Option<(String, String)> = sqlx::query_as(
        "SELECT id, name FROM ( \
             SELECT i.id, i.place, \
                    coalesce(nullif(blank.list_settings(obj_description(c.oid, 'pg_class')) \
                                        ->> 'name', ''), i.id) AS name \
               FROM blank.list_ids() WITH ORDINALITY i (id, place) \
               JOIN pg_class c ON c.relnamespace = 'org'::regnamespace AND c.relname = i.id) l \
          WHERE id = $1 OR lower(name) = lower($2) OR id = $2 \
          ORDER BY id = $1 DESC NULLS LAST, name = $2 DESC, place LIMIT 1",
    )
    .bind(id)
    .bind(name)
    .fetch_optional(&mut *conn)
    .await
    .context("look for the list that answers go to")?;
    let Some((id, name)) = found else {
        return Ok(None);
    };
    let columns: Vec<String> = sqlx::query_scalar("SELECT name FROM blank.list_columns($1)")
        .bind(&id)
        .fetch_all(&mut *conn)
        .await
        .context("read the columns of the list that answers go to")?;
    let declared = crate::edits::list_declaration(&mut *conn, &id).await?;
    let needed = match &declared {
        Some(list) => only_answered(&mut *conn, list, &columns).await?,
        None => Vec::new(),
    };
    let takes_rows = declared.as_ref().is_some_and(|list| list.can_add);
    let written = declared.into_iter().flat_map(|list| list.columns);
    Ok(Some(WhatsAppAnswerList {
        id,
        name,
        columns,
        written: written.filter_map(|column| column.view_column).collect(),
        needed,
        takes_rows,
    }))
}

impl Database {
    /// Whether the workspace has a list with this id, also one that the person can't see.
    pub fn whatsapp_list_is_there(
        &self,
        id: &str,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let (db, id) = (self.clone(), id.to_string());
        self.run(async move {
            read(&db, WhatsAppBy::Blank, async |conn| {
                sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM pg_class c \
                      WHERE c.relnamespace = 'org'::regnamespace AND c.relname = $1 \
                        AND blank.list_settings(obj_description(c.oid, 'pg_class')) IS NOT NULL)",
                )
                .bind(&id)
                .fetch_one(&mut *conn)
                .await
                .context("look whether a list is there")
            })
            .await
        })
    }

    /// The list that answers go to, as the person who asks sees it: by its id, or by its name
    /// when no list has the id.
    pub fn whatsapp_answer_list(
        &self,
        id: Option<&str>,
        name: &str,
    ) -> impl Future<Output = anyhow::Result<Option<WhatsAppAnswerList>>> + Send + 'static {
        let (db, id, name) = (self.clone(), id.map(str::to_string), name.to_string());
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                answer_list(conn, id.as_deref(), &name).await
            })
            .await
        })
    }
}
