//! One row of a WhatsApp table: reading it, adding it, changing it and taking it out, the
//! same way for every table.

use anyhow::Context;
use sqlx::postgres::{PgConnection, PgRow, Postgres};
use sqlx::{AssertSqlSafe, FromRow, QueryBuilder};

use super::{read, write};
use crate::Database;

/// Who does something in WhatsApp's tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhatsAppBy {
    /// The person asking. Postgres decides what they see and may do.
    Person,
    /// Blank itself, for what Meta reports.
    Blank,
}

/// A row of one of WhatsApp's tables.
pub trait WhatsAppRow:
    for<'r> FromRow<'r, PgRow> + Default + Send + Sync + Unpin + 'static
{
    const TABLE: &'static str;
    /// Its columns, apart by spaces. `@` stands before a moment, `!` before one that is now
    /// when it isn't given, `*` before many moments, `~` before a day, `$` before a cost and
    /// `=` before all of these when Postgres fills it in.
    const COLUMNS: &'static str;
    /// Which row is meant, with `{}` where each part of the key goes.
    const KEY: &'static str;
    /// Binds what it holds for a column.
    #[doc(hidden)]
    fn push(&self, column: &str, sql: &mut QueryBuilder<Postgres>);
    /// Whether another row holds the same for a column.
    #[doc(hidden)]
    fn same(&self, other: &Self, column: &str) -> bool;
}

/// Makes a struct a row of a table: its fields are read and written by their names.
macro_rules! kept {
    ($table:literal, $key:literal, $columns:literal,
     $(#[$about:meta])* pub struct $name:ident {
        $($(#[$said:meta])* pub $field:ident: $holds:ty,)*
    }) => {
        $(#[$about])*
        #[derive(Clone, Default, PartialEq)]
        pub struct $name { $($(#[$said])* pub $field: $holds,)* }

        impl<'r> sqlx::FromRow<'r, sqlx::postgres::PgRow> for $name {
            fn from_row(row: &'r sqlx::postgres::PgRow) -> sqlx::Result<Self> {
                use sqlx::Row;
                Ok(Self { $($field: row.try_get(stringify!($field))?,)* })
            }
        }

        impl $crate::whatsapp::WhatsAppRow for $name {
            const TABLE: &'static str = $table;
            const COLUMNS: &'static str = $columns;
            const KEY: &'static str = $key;
            fn push(&self, column: &str, sql: &mut sqlx::QueryBuilder<sqlx::Postgres>) {
                match column {
                    $(stringify!($field) => { sql.push_bind(self.$field.clone()); })*
                    _ => { sql.push("NULL"); }
                }
            }
            fn same(&self, other: &Self, column: &str) -> bool {
                match column {
                    $(stringify!($field) => self.$field == other.$field,)*
                    _ => true,
                }
            }
        }
    };
}
pub(crate) use kept;

/// The columns of a table as they are read, each under its own name.
pub(crate) fn select(alias: &str, columns: &str) -> String {
    let read = columns.split_whitespace().map(|column| one(alias, column));
    read.collect::<Vec<_>>().join(", ")
}

fn one(alias: &str, column: &str) -> String {
    match column.split_at(1) {
        ("@" | "!", name) => {
            format!("{} AS {name}", super::seconds(&format!("{alias}.{name}")))
        }
        ("*", name) => format!(
            "ARRAY(SELECT {} FROM unnest({alias}.{name}) m) AS {name}",
            super::seconds("m")
        ),
        ("~", name) => format!("{alias}.{name}::text AS {name}"),
        ("$", name) => format!("({alias}.{name} * 10000)::bigint AS {name}"),
        ("=", column) => one(alias, column),
        _ => format!("{alias}.{column}"),
    }
}

/// Binds what a row holds for one column.
fn push<T: WhatsAppRow>(sql: &mut QueryBuilder<Postgres>, row: &T, column: &str) {
    match column.split_at(1) {
        (mark @ ("@" | "!"), name) => {
            // A moment without an end is the largest number here and infinity in Postgres.
            let now = if mark == "!" {
                "WHEN m = 0 THEN now()"
            } else {
                ""
            };
            sql.push(format!(
                "(SELECT CASE WHEN m = {} THEN 'infinity' {now} ELSE to_timestamp(m) END \
                    FROM (VALUES (",
                i64::MAX
            ));
            row.push(name, sql);
            sql.push("::bigint)) AS given (m))");
        }
        ("*", name) => {
            sql.push("ARRAY(SELECT to_timestamp(m) FROM unnest(");
            row.push(name, sql);
            sql.push("::bigint[]) m)");
        }
        ("~", name) => {
            row.push(name, sql);
            sql.push("::text::date");
        }
        ("$", name) => {
            row.push(name, sql);
            sql.push("::bigint / 10000.0");
        }
        _ => row.push(column, sql),
    }
}

/// The columns that are written: all but the ones Postgres fills in.
fn written<T: WhatsAppRow>() -> impl Iterator<Item = (&'static str, &'static str)> {
    T::COLUMNS
        .split_whitespace()
        .filter(|column| !column.starts_with('='))
        .map(|column| (column, column.trim_start_matches(['@', '!', '*', '~', '$'])))
}

fn push_key<T: WhatsAppRow>(sql: &mut QueryBuilder<Postgres>, key: &[String]) {
    let mut parts = T::KEY.split("{}");
    sql.push(" WHERE ").push(parts.next().unwrap_or("false"));
    for (part, value) in parts.zip(key) {
        sql.push_bind(value.clone()).push(part);
    }
}

pub(crate) async fn get<T: WhatsAppRow>(
    conn: &mut PgConnection,
    key: &[String],
    lock: bool,
) -> anyhow::Result<Option<T>> {
    let mut sql = QueryBuilder::new(format!(
        "SELECT {} FROM {} t",
        select("t", T::COLUMNS),
        T::TABLE
    ));
    push_key::<T>(&mut sql, key);
    if lock {
        sql.push(" FOR UPDATE");
    }
    sql.build_query_as()
        .fetch_optional(conn)
        .await
        .with_context(|| format!("read a row of {}", T::TABLE))
}

/// Adds rows and gives them as they were kept. With `once`, a row that is there already is
/// left out.
pub(crate) async fn add_many<T: WhatsAppRow>(
    conn: &mut PgConnection,
    rows: &[T],
    once: bool,
) -> anyhow::Result<Vec<T>> {
    let names: Vec<&str> = written::<T>().map(|(_, name)| name).collect();
    let mut kept = Vec::with_capacity(rows.len());
    // Postgres takes only so many values at once.
    for some in rows.chunks(500) {
        let mut sql = QueryBuilder::new(format!(
            "INSERT INTO {} AS t ({}) VALUES ",
            T::TABLE,
            names.join(", ")
        ));
        for (at, row) in some.iter().enumerate() {
            for (at, (column, _)) in written::<T>().enumerate() {
                sql.push(if at == 0 { "(" } else { ", " });
                push(&mut sql, row, column);
            }
            sql.push(if at + 1 == some.len() { ")" } else { "), " });
        }
        if once {
            sql.push(" ON CONFLICT DO NOTHING");
        }
        sql.push(" RETURNING ").push(select("t", T::COLUMNS));
        let mut added = sql
            .build_query_as()
            .fetch_all(&mut *conn)
            .await
            .with_context(|| format!("add rows to {}", T::TABLE))?;
        kept.append(&mut added);
    }
    Ok(kept)
}

/// One row by Meta's own id of it.
pub(crate) async fn by_meta_id<T: WhatsAppRow>(
    conn: &mut PgConnection,
    id: &str,
    lock: bool,
) -> anyhow::Result<Option<T>> {
    let lock = if lock { "FOR UPDATE" } else { "" };
    let sql = format!(
        "SELECT {} FROM {} t WHERE t.meta_id = $1 {lock}",
        select("t", T::COLUMNS),
        T::TABLE
    );
    sqlx::query_as(AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(conn)
        .await
        .with_context(|| format!("read a row of {} by Meta's id", T::TABLE))
}

/// Writes the columns in which a row is no longer what it was.
pub(crate) async fn save<T: WhatsAppRow>(
    conn: &mut PgConnection,
    key: &[String],
    before: &T,
    row: &T,
) -> anyhow::Result<()> {
    let changed: Vec<_> = written::<T>()
        .filter(|(_, name)| !row.same(before, name))
        .collect();
    if changed.is_empty() {
        return Ok(());
    }
    let mut sql = QueryBuilder::new(format!("UPDATE {} t SET ", T::TABLE));
    for (at, (column, name)) in changed.into_iter().enumerate() {
        sql.push(if at == 0 { "" } else { ", " })
            .push(name)
            .push(" = ");
        push(&mut sql, row, column);
    }
    push_key::<T>(&mut sql, key);
    sql.build()
        .execute(conn)
        .await
        .with_context(|| format!("change a row of {}", T::TABLE))?;
    Ok(())
}

/// Takes a row out. Gives whether there was one.
pub(crate) async fn remove<T: WhatsAppRow>(
    conn: &mut PgConnection,
    key: &[String],
) -> anyhow::Result<bool> {
    let mut sql = QueryBuilder::new(format!("DELETE FROM {} t", T::TABLE));
    push_key::<T>(&mut sql, key);
    let gone = sql
        .build()
        .execute(conn)
        .await
        .with_context(|| format!("take a row out of {}", T::TABLE))?;
    Ok(gone.rows_affected() > 0)
}

fn owned(key: &[&str]) -> Vec<String> {
    key.iter().map(|part| part.to_string()).collect()
}

impl Database {
    /// One row of a WhatsApp table by its key, such as a number by its name.
    pub fn whatsapp_row<T: WhatsAppRow>(
        &self,
        by: WhatsAppBy,
        key: &[&str],
    ) -> impl Future<Output = anyhow::Result<Option<T>>> + Send + 'static {
        let (db, key) = (self.clone(), owned(key));
        self.run(async move { read(&db, by, async |conn| get(conn, &key, false).await).await })
    }

    /// One row by Meta's own id of it, in a table whose rows have one.
    pub fn whatsapp_row_of_meta<T: WhatsAppRow>(
        &self,
        by: WhatsAppBy,
        meta_id: &str,
    ) -> impl Future<Output = anyhow::Result<Option<T>>> + Send + 'static {
        let (db, meta_id) = (self.clone(), meta_id.to_string());
        self.run(async move {
            read(&db, by, async |conn| {
                by_meta_id(conn, &meta_id, false).await
            })
            .await
        })
    }

    /// Adds a row and gives it as it was kept. A moment that isn't given is now.
    pub fn add_whatsapp_row<T: WhatsAppRow>(
        &self,
        by: WhatsAppBy,
        row: T,
    ) -> impl Future<Output = anyhow::Result<T>> + Send + 'static {
        let added = self.add_whatsapp_rows(by, vec![row]);
        async move { added.await?.pop().context("a row that was added") }
    }

    /// Adds many rows, all of them or none, such as the people of a campaign.
    pub fn add_whatsapp_rows<T: WhatsAppRow>(
        &self,
        by: WhatsAppBy,
        rows: Vec<T>,
    ) -> impl Future<Output = anyhow::Result<Vec<T>>> + Send + 'static {
        let db = self.clone();
        self.run(
            async move { write(&db, by, async |conn| add_many(conn, &rows, false).await).await },
        )
    }

    /// Changes a row and gives it as it is now. Nobody else changes it meanwhile. `None`
    /// when there is no such row, or not for this person.
    pub fn change_whatsapp_row<T: WhatsAppRow + Clone>(
        &self,
        by: WhatsAppBy,
        key: &[&str],
        change: impl FnOnce(&mut T) + Send + 'static,
    ) -> impl Future<Output = anyhow::Result<Option<T>>> + Send + 'static {
        let (db, key) = (self.clone(), owned(key));
        self.run(async move {
            write(&db, by, async |conn| {
                let Some(before) = get::<T>(&mut *conn, &key, true).await? else {
                    return Ok(None);
                };
                let mut row = before.clone();
                change(&mut row);
                save(&mut *conn, &key, &before, &row).await?;
                Ok(Some(row))
            })
            .await
        })
    }

    /// Changes many rows, all of them or none, and gives them as they are now. One that isn't
    /// there, or not for this person, is left out.
    pub fn change_whatsapp_rows<T: WhatsAppRow + Clone>(
        &self,
        by: WhatsAppBy,
        mut keys: Vec<Vec<String>>,
        change: impl Fn(&mut T) + Send + Sync + 'static,
    ) -> impl Future<Output = anyhow::Result<Vec<T>>> + Send + 'static {
        let db = self.clone();
        // Two people who change the same ones wait for each other, and never both at once.
        keys.sort_unstable();
        self.run(async move {
            write(&db, by, async |conn| {
                let mut changed = Vec::with_capacity(keys.len());
                for key in &keys {
                    let Some(before) = get::<T>(&mut *conn, key, true).await? else {
                        continue;
                    };
                    let mut row = before.clone();
                    change(&mut row);
                    save(&mut *conn, key, &before, &row).await?;
                    changed.push(row);
                }
                Ok(changed)
            })
            .await
        })
    }

    /// Takes a row out with what belongs to it. Gives whether there was one.
    pub fn remove_whatsapp_row<T: WhatsAppRow>(
        &self,
        by: WhatsAppBy,
        key: &[&str],
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let (db, key) = (self.clone(), owned(key));
        self.run(async move { write(&db, by, async |conn| remove::<T>(conn, &key).await).await })
    }
}
