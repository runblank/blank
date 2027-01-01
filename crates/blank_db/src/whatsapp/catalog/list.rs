//! The owner's list that holds the products.

use anyhow::Context;
use serde_json::Value;
use sqlx::{AssertSqlSafe, PgConnection};

use crate::whatsapp::{WhatsAppBy, answer_list::answer_list, read};
use crate::{Database, quote_identifier};

/// One of the owner's lists, as somebody chooses it for the products.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WhatsAppProductList {
    /// Stays the same when the list is renamed.
    pub id: String,
    pub name: String,
    /// The names of its columns, and those in the table of the ones that can be edited.
    pub columns: Vec<(String, Option<String>)>,
    /// Its settings say what names a row.
    pub has_key: bool,
}

impl WhatsAppProductList {
    /// The column with this name, which can also be written as the table has it.
    pub fn column(&self, called: &str) -> Option<&str> {
        let called = called.trim();
        let shown = self.columns.iter().map(|(shown, _)| shown.as_str());
        let mut same = shown.clone().filter(|shown| *shown == called);
        let mut alike = shown.filter(|shown| shown.to_lowercase() == called.to_lowercase());
        let mut in_table = self.columns.iter();
        same.next().or_else(|| alike.next()).or_else(|| {
            let found = in_table.find(|(_, name)| name.as_deref() == Some(called));
            found.map(|(shown, _)| shown.as_str())
        })
    }

    /// What the table calls the column with this name. Nothing when nobody can write into it.
    pub fn in_table(&self, called: &str) -> Option<&str> {
        let called = self.column(called)?;
        let found = self.columns.iter().find(|(shown, _)| shown == called);
        found.and_then(|(_, name)| name.as_deref())
    }
}

/// Which column of the list holds what.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WhatsAppProductColumns {
    pub name: String,
    pub price: String,
    pub picture: String,
    /// Missing when the key of a row is its code.
    pub code: Option<String>,
    pub about: Option<String>,
    pub stock: Option<String>,
}

/// One row of the list, as it is written there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WhatsAppProductRow {
    /// The key of the row, when the list has one.
    pub key: Option<Value>,
    pub name: Option<String>,
    pub price: Option<String>,
    pub picture: Option<String>,
    pub code: Option<String>,
    pub about: Option<String>,
    pub stock: Option<String>,
}

/// The key, name, price, picture, code, description and stock of a row.
type Cells = (
    Option<Value>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

impl WhatsAppProductRow {
    fn of((key, name, price, picture, code, about, stock): Cells) -> WhatsAppProductRow {
        WhatsAppProductRow {
            key,
            name,
            price,
            picture,
            code,
            about,
            stock,
        }
    }

    /// Its code: what stands in the column for it, and otherwise the key of the row.
    pub fn code(&self) -> Option<String> {
        let written = self.code.as_deref().unwrap_or_default().trim();
        if !written.is_empty() {
            return Some(written.to_string());
        }
        let parts = self.key.as_ref()?.as_object()?.values();
        let parts = parts.map(|part| match part {
            Value::String(text) => text.clone(),
            part => part.to_string(),
        });
        let code = parts.collect::<Vec<_>>().join("-");
        (!code.is_empty()).then_some(code)
    }
}

impl Database {
    /// The list that products come from, as the person who asks sees it: by its id, or by its
    /// name when no list has the id.
    pub fn whatsapp_product_list(
        &self,
        id: Option<&str>,
        name: &str,
    ) -> impl Future<Output = anyhow::Result<Option<WhatsAppProductList>>> + Send + 'static {
        let (db, id, name) = (self.clone(), id.map(str::to_string), name.to_string());
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                let Some(list) = answer_list(&mut *conn, id.as_deref(), &name).await? else {
                    return Ok(None);
                };
                let declared = crate::edits::list_declaration(&mut *conn, &list.id).await?;
                let declared = declared
                    .map(|declared| declared.columns)
                    .unwrap_or_default();
                let in_table = |shown: &String| {
                    let mut columns = declared.iter();
                    let column = columns.find(|column| column.view_column.as_ref() == Some(shown));
                    column.map(|column| column.table_column.clone())
                };
                let columns = list.columns.iter();
                Ok(Some(WhatsAppProductList {
                    has_key: key_of(conn, &list.id).await? != NO_KEY,
                    columns: columns
                        .map(|shown| (shown.clone(), in_table(shown)))
                        .collect(),
                    id: list.id,
                    name: list.name,
                }))
            })
            .await
        })
    }

    /// The rows of the list, in its order. Nothing when the list or one of these columns isn't
    /// there.
    pub fn whatsapp_product_rows(
        &self,
        list: &str,
        columns: WhatsAppProductColumns,
    ) -> impl Future<Output = anyhow::Result<Option<Vec<WhatsAppProductRow>>>> + Send + 'static
    {
        let (db, list) = (self.clone(), list.to_string());
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                let shown: Vec<String> = shown(&mut *conn, &list).await?;
                let mut cells = Vec::new();
                for column in [
                    Some(columns.name),
                    Some(columns.price),
                    Some(columns.picture),
                    columns.code,
                    columns.about,
                    columns.stock,
                ] {
                    cells.push(match column {
                        Some(column) if !shown.contains(&column) => return Ok(None),
                        Some(column) => format!("t.{}::text", quote_identifier(&column)),
                        None => "NULL::text".to_string(),
                    });
                }
                let sql = format!(
                    "SELECT {}, {} FROM org.{} t",
                    key_of(&mut *conn, &list).await?,
                    cells.join(", "),
                    quote_identifier(&list)
                );
                let rows: Vec<Cells> = sqlx::query_as(AssertSqlSafe(sql))
                    .fetch_all(conn)
                    .await
                    .context("read the products of a list")?;
                let rows = rows.into_iter().map(WhatsAppProductRow::of);
                Ok(Some(rows.collect()))
            })
            .await
        })
    }

    /// A number that is another one as soon as anything in the list is different. Nothing when
    /// there is no such list.
    pub fn whatsapp_products_stand(
        &self,
        list: &str,
    ) -> impl Future<Output = anyhow::Result<Option<String>>> + Send + 'static {
        let (db, list) = (self.clone(), list.to_string());
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                if shown(&mut *conn, &list).await?.is_empty() {
                    return Ok(None);
                }
                let sql = format!(
                    "SELECT count(*) || ' ' || coalesce(sum(hashtextextended(t::text, 0)), 0) \
                       FROM org.{} t",
                    quote_identifier(&list)
                );
                let stands = sqlx::query_scalar(AssertSqlSafe(sql)).fetch_one(conn).await;
                Ok(Some(stands.context("look whether the products changed")?))
            })
            .await
        })
    }
}

/// What the key of a row is written as when a list has none.
const NO_KEY: &str = "NULL::jsonb";

/// What gives the key of a row `t` of this list.
async fn key_of(conn: &mut PgConnection, list: &str) -> anyhow::Result<String> {
    sqlx::query_scalar("SELECT row_key FROM blank.list_row_sql($1)")
        .bind(list)
        .fetch_one(conn)
        .await
        .context("ask what names a row of a list")
}

async fn shown(conn: &mut PgConnection, list: &str) -> anyhow::Result<Vec<String>> {
    sqlx::query_scalar("SELECT name FROM blank.list_columns($1)")
        .bind(list)
        .fetch_all(conn)
        .await
        .context("read the columns of a list with products")
}
