//! Reading a part of one of WhatsApp's lists: searched, filtered, sorted, with the true
//! count. Only the rows that are shown are read.

use anyhow::Context;
use blank_core::{Filter, ListQuery, ValueCount};
use sqlx::postgres::{PgConnection, PgRow, Postgres};
use sqlx::{FromRow, QueryBuilder};

use super::kept::select;
use super::{WhatsAppBy, read};
use crate::Database;

/// The most rows one read gives.
const MOST_ROWS: u64 = 200;

/// Which part of a list to read. It has no `Debug`, because of the words that are searched.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct WhatsAppFind {
    /// What to search, filter and sort by. A column is named as in its table.
    pub find: ListQuery,
    /// How many rows to leave out before the first one.
    pub from: u64,
    /// How many rows to read at most.
    pub count: u64,
}

/// A part of a list.
#[derive(Clone, PartialEq, Eq)]
pub struct WhatsAppPart<T> {
    pub rows: Vec<T>,
    /// How many rows stand before the first one.
    pub from: u64,
    /// How many rows the search and the filters leave.
    pub total: u64,
    /// How many rows there are without a search and filters.
    pub all: u64,
}

impl<T> Default for WhatsAppPart<T> {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            from: 0,
            total: 0,
            all: 0,
        }
    }
}

/// A row that one of WhatsApp's lists shows.
pub trait WhatsAppListed: for<'r> FromRow<'r, PgRow> + Send + Unpin + 'static {
    /// What the list is about before anybody searches it, such as one campaign.
    type Of: Send + Sync + 'static;
    #[doc(hidden)]
    const LIST: WhatsAppList;
    /// Adds the condition that leaves only what the list is about.
    #[doc(hidden)]
    fn only(of: &Self::Of, sql: &mut QueryBuilder<Postgres>);
}

/// How a list is read. Everything in it is Blank's own SQL; what a person typed is only
/// ever bound.
pub struct WhatsAppList {
    /// What is read, with the rows themselves as `t`.
    pub(crate) from: &'static str,
    /// The columns of the row, as [`super::WhatsAppRow::COLUMNS`] writes them, and what is
    /// read besides.
    pub(crate) row: &'static str,
    pub(crate) besides: &'static str,
    /// What can be sorted and filtered by: its name and how it is read. `@` stands before
    /// a moment, which is filtered by its day, `#` before a number, and `!` before what
    /// leaves out the rows with the values to filter by.
    pub(crate) columns: &'static [(&'static str, &'static str)],
    /// The texts a search looks in.
    pub(crate) words: &'static str,
    /// The order without a sort, which also settles what a sort leaves equal.
    pub(crate) order: &'static str,
}

/// In the place of what the values of a column are compared as: a filter leaves them out.
const NOT: &str = "not";

/// How a column is read, and as what its values are compared.
fn column(list: &WhatsAppList, name: &str) -> anyhow::Result<(&'static str, Option<&'static str>)> {
    list.columns
        .iter()
        .find_map(|(known, read)| match known.split_at(1) {
            ("@", known) if known == name => Some((*read, Some("date"))),
            ("#", known) if known == name => Some((*read, Some("numeric"))),
            ("!", known) if known == name => Some((*read, Some(NOT))),
            _ if *known == name => Some((*read, None)),
            _ => None,
        })
        .with_context(|| format!("there is no column {name} in this list"))
}

/// A column's value as plain text, a moment by its day. An empty one is the empty text.
fn shown((read, kind): (&str, Option<&str>)) -> String {
    match kind {
        Some("date") => format!("coalesce(({read})::date::text, '')"),
        _ => format!("coalesce(({read})::text, '')"),
    }
}

/// A word as a LIKE pattern in which every character means itself.
pub(super) fn escaped(word: &str) -> String {
    let word = word.replace('\\', "\\\\").replace('%', "\\%");
    format!("%{}%", word.replace('_', "\\_"))
}

fn start<T: WhatsAppListed>(what: &str, of: &T::Of) -> QueryBuilder<Postgres> {
    let mut sql = QueryBuilder::new(format!("SELECT {what} FROM {} WHERE ", T::LIST.from));
    T::only(of, &mut sql);
    sql
}

/// Adds the search and the filters, leaving out the filter on `but`. `found` are the ids
/// of rows that the search found elsewhere, such as chats by the words of their messages.
fn narrow(
    list: &WhatsAppList,
    sql: &mut QueryBuilder<Postgres>,
    find: &ListQuery,
    but: Option<&str>,
    found: &[String],
) -> anyhow::Result<()> {
    let words = crate::finds::search_words(find.search.as_deref());
    if !words.is_empty() {
        sql.push(" AND ((true");
        for word in words {
            sql.push(format!(" AND concat_ws(' ', {}) ILIKE ", list.words))
                .push_bind(escaped(&word));
        }
        sql.push(")");
        if !found.is_empty() {
            sql.push(" OR t.id = ANY(")
                .push_bind(found.to_vec())
                .push(")");
        }
        sql.push(")");
    }
    for filter in &find.filters {
        if Some(filter.column.as_str()) != but {
            push_filter(sql, column(list, &filter.column)?, filter);
        }
    }
    Ok(())
}

fn push_filter(sql: &mut QueryBuilder<Postgres>, column: (&str, Option<&str>), filter: &Filter) {
    let (read, kind) = column;
    let not = if kind == Some(NOT) { "NOT " } else { "" };
    if !filter.keep.is_empty() {
        sql.push(format!(" AND {not}{} = ANY(", shown(column)))
            .push_bind(filter.keep.clone())
            .push(")");
    }
    let kind = kind.filter(|kind| *kind != NOT).unwrap_or("text");
    for (end, sign) in [(&filter.from, ">="), (&filter.to, "<=")] {
        if let Some(end) = end {
            sql.push(format!(" AND ({read})::{kind} {sign} "))
                .push_bind(end.clone())
                .push(format!("::text::{kind}"));
        }
    }
}

async fn count(conn: &mut PgConnection, mut sql: QueryBuilder<Postgres>) -> anyhow::Result<u64> {
    let count: i64 = sql
        .build_query_scalar()
        .fetch_one(conn)
        .await
        .context("count a WhatsApp list")?;
    Ok(count as u64)
}

/// Reads one part of a list.
pub(crate) async fn part<T: WhatsAppListed>(
    conn: &mut PgConnection,
    of: &T::Of,
    asked: &WhatsAppFind,
    found: &[String],
) -> anyhow::Result<WhatsAppPart<T>> {
    let (list, find) = (T::LIST, &asked.find);
    let all = count(&mut *conn, start::<T>("count(*)", of)).await?;
    let total = if find.search.is_some() || !find.filters.is_empty() {
        let mut sql = start::<T>("count(*)", of);
        narrow(&list, &mut sql, find, None, found)?;
        count(&mut *conn, sql).await?
    } else {
        all
    };
    let mut sql = start::<T>(&(select("t", list.row) + list.besides), of);
    narrow(&list, &mut sql, find, None, found)?;
    sql.push(" ORDER BY ");
    if let Some(sort) = &find.sort {
        let (read, _) = column(&list, &sort.column)?;
        let way = if sort.descending { "DESC" } else { "ASC" };
        sql.push(format!("{read} {way}, "));
    }
    sql.push(list.order)
        .push(" LIMIT ")
        .push_bind(asked.count.min(MOST_ROWS) as i64)
        .push(" OFFSET ")
        .push_bind(i64::try_from(asked.from).unwrap_or(i64::MAX));
    let rows = sql
        .build_query_as()
        .fetch_all(&mut *conn)
        .await
        .context("read a part of a WhatsApp list")?;
    Ok(WhatsAppPart {
        rows,
        from: asked.from,
        total,
        all,
    })
}

async fn values<T: WhatsAppListed>(
    conn: &mut PgConnection,
    of: &T::Of,
    name: &str,
    find: &ListQuery,
) -> anyhow::Result<Vec<ValueCount>> {
    let list = T::LIST;
    let what = format!("{} AS value, count(*)", shown(column(&list, name)?));
    let mut sql = start::<T>(&what, of);
    narrow(&list, &mut sql, find, Some(name), &[])?;
    sql.push(" GROUP BY 1 ORDER BY 2 DESC, 1 LIMIT ")
        .push_bind(MOST_ROWS as i64);
    let rows: Vec<(String, i64)> = sql
        .build_query_as()
        .fetch_all(conn)
        .await
        .context("count the values of a WhatsApp column")?;
    Ok(rows
        .into_iter()
        .map(|(value, count)| ValueCount {
            value,
            count: count as u64,
        })
        .collect())
}

impl Database {
    /// A part of one of WhatsApp's lists, as the person asking sees it.
    pub fn whatsapp_list<T: WhatsAppListed>(
        &self,
        of: T::Of,
        asked: WhatsAppFind,
    ) -> impl Future<Output = anyhow::Result<WhatsAppPart<T>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                part::<T>(conn, &of, &asked, &[]).await
            })
            .await
        })
    }

    /// The values a column of a list holds, each with its count, the most frequent first.
    /// Only rows that the search and the other filters leave are counted.
    pub fn whatsapp_values<T: WhatsAppListed>(
        &self,
        of: T::Of,
        column: &str,
        find: ListQuery,
    ) -> impl Future<Output = anyhow::Result<Vec<ValueCount>>> + Send + 'static {
        let (db, column) = (self.clone(), column.to_string());
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                values::<T>(conn, &of, &column, &find).await
            })
            .await
        })
    }
}
