//! One row of a WhatsApp table: reading it, adding it, changing it and taking it out, the
//! same way for every table.

use anyhow::Context;
use sqlx::postgres::{PgConnection, PgRow, Postgres};
use sqlx::{FromRow, QueryBuilder};

use super::read;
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
    /// when it isn't given, `$` before a cost and `=` before what Postgres fills in.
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
    let read: Vec<String> = columns
        .split_whitespace()
        .map(|column| match column.split_at(1) {
            ("@" | "!", name) => {
                format!("{} AS {name}", super::seconds(&format!("{alias}.{name}")))
            }
            ("$", name) => format!("({alias}.{name} * 10000)::bigint AS {name}"),
            ("=", name) => format!("{alias}.{name}"),
            _ => format!("{alias}.{column}"),
        })
        .collect();
    read.join(", ")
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
) -> anyhow::Result<Option<T>> {
    let mut sql = QueryBuilder::new(format!(
        "SELECT {} FROM {} t",
        select("t", T::COLUMNS),
        T::TABLE
    ));
    push_key::<T>(&mut sql, key);
    sql.build_query_as()
        .fetch_optional(conn)
        .await
        .with_context(|| format!("read a row of {}", T::TABLE))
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
        self.run(async move { read(&db, by, async |conn| get(conn, &key).await).await })
    }
}
