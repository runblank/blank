//! The people with a phone number in the owner's own lists.

use anyhow::Context;
use blank_core::FieldKind;
use sqlx::{AssertSqlSafe, PgConnection};

use super::find::escaped;
use super::{WhatsAppBy, WhatsAppPart, read};
use crate::{Database, quote_identifier, quote_literal};

/// The most people one read gives.
pub(super) const MOST_PEOPLE: u64 = 200;

/// Somebody with a phone number in one of the owner's lists.
#[derive(Clone, PartialEq, Eq)]
pub struct WhatsAppPerson {
    pub person: String,
    /// As it stands in the first list they are in.
    pub phone: String,
    /// The names of the lists they are in.
    pub lists: Vec<String>,
}

/// One of the owner's lists that has a column for phone numbers.
pub(super) struct PhoneList {
    /// The view it is read from, and what it is called.
    pub(super) view: String,
    pub(super) name: String,
    /// The column that names a row, which is the first one shown.
    pub(super) person: String,
    pub(super) phone: String,
    /// The columns as they are shown, each with its name in the table when it can be edited.
    pub(super) columns: Vec<(String, Option<String>)>,
}

/// The lists whose settings say that a column holds phone numbers. One that can't be read
/// is left out.
pub(super) async fn phone_lists(conn: &mut PgConnection) -> anyhow::Result<Vec<PhoneList>> {
    let lists: Vec<(String, String)> = sqlx::query_as("SELECT id, name FROM blank.lists()")
        .fetch_all(&mut *conn)
        .await
        .context("read the lists to look for phone numbers")?;
    let mut with_phone = Vec::new();
    for (view, name) in lists {
        with_phone.extend(phone_list(&mut *conn, view, name).await?);
    }
    Ok(with_phone)
}

/// One list, when it has a column with phone numbers and can be read.
pub(super) async fn phone_list(
    conn: &mut PgConnection,
    view: String,
    name: String,
) -> anyhow::Result<Option<PhoneList>> {
    let Some(declared) = crate::edits::list_declaration(&mut *conn, &view).await? else {
        return Ok(None);
    };
    let phone = declared
        .columns
        .iter()
        .find(|column| column.spec.kind == FieldKind::Phone)
        .and_then(|column| column.view_column.clone());
    let Some(phone) = phone else {
        return Ok(None);
    };
    let shown: Vec<String> = sqlx::query_scalar("SELECT name FROM blank.list_columns($1)")
        .bind(&view)
        .fetch_all(&mut *conn)
        .await
        .context("read the columns of a list with phone numbers")?;
    let person = shown.iter().find(|column| **column != phone).cloned();
    let in_table = |shown: &String| {
        let mut columns = declared.columns.iter();
        let column = columns.find(|column| column.view_column.as_ref() == Some(shown));
        column.map(|column| column.table_column.clone())
    };
    let list = PhoneList {
        person: person.unwrap_or_else(|| phone.clone()),
        columns: shown
            .iter()
            .map(|name| (name.clone(), in_table(name)))
            .collect(),
        view,
        name,
        phone,
    };
    Ok(readable(&mut *conn, &list).await?.then_some(list))
}

/// Whether a list can be read at all, so that one broken list doesn't hide the others.
async fn readable(conn: &mut PgConnection, list: &PhoneList) -> anyhow::Result<bool> {
    let mut inner = sqlx::Connection::begin(conn)
        .await
        .context("begin to try a list")?;
    let sql = format!("SELECT 1 FROM org.{} LIMIT 0", quote_identifier(&list.view));
    let tried = sqlx::query(AssertSqlSafe(sql)).execute(&mut *inner).await;
    inner.rollback().await.context("end trying a list")?;
    match tried {
        Ok(_) => Ok(true),
        Err(sqlx::Error::Database(_)) => Ok(false),
        Err(error) => Err(error).context("try a list"),
    }
}

/// Everybody in these lists, each phone number once, as the table `people`.
pub(super) fn people_of(lists: &[PhoneList]) -> String {
    let none = "SELECT 0 AS at, '' AS list, '' AS person, '' AS phone, '' AS digits WHERE false";
    let mut rows: Vec<String> = lists
        .iter()
        .enumerate()
        .map(|(at, list)| {
            let phone = quote_identifier(&list.phone);
            format!(
                "SELECT {at} AS at, {} AS list, v.{}::text AS person, v.{phone}::text AS phone, \
                        regexp_replace(v.{phone}::text, '\\D', '', 'g') AS digits \
                   FROM org.{} v WHERE v.{phone} IS NOT NULL",
                quote_literal(&list.name),
                quote_identifier(&list.person),
                quote_identifier(&list.view),
            )
        })
        .collect();
    if rows.is_empty() {
        rows.push(none.to_string());
    }
    format!(
        "WITH in_list AS ( \
             SELECT digits, at, list, min(coalesce(person, phone)) AS person, \
                    min(phone) AS phone \
               FROM ({}) r WHERE length(digits) BETWEEN 7 AND 15 GROUP BY digits, at, list \
         ), people AS ( \
             SELECT digits, (array_agg(person ORDER BY at))[1] AS person, \
                    (array_agg(phone ORDER BY at))[1] AS phone, \
                    array_agg(list ORDER BY at) AS lists \
               FROM in_list GROUP BY digits \
         )",
        rows.join(" UNION ALL ")
    )
}

/// The words of a search, as `ILIKE ALL` takes them.
pub(super) fn words_of(search: Option<&str>) -> Vec<String> {
    let words = crate::finds::search_words(search);
    words.iter().map(|word| escaped(word)).collect()
}

impl Database {
    /// A part of the people with a phone number in the owner's lists, each once, by name.
    /// The search looks in the names and in the numbers, however they are written.
    pub fn whatsapp_people(
        &self,
        search: Option<&str>,
        from: u64,
        count: u64,
    ) -> impl Future<Output = anyhow::Result<WhatsAppPart<WhatsAppPerson>>> + Send + 'static {
        let db = self.clone();
        let words = words_of(search);
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                let lists = phone_lists(&mut *conn).await?;
                let people = people_of(&lists);
                let found = "concat_ws(' ', person, phone, digits) ILIKE ALL ($1)";
                let (all, total): (i64, i64) = sqlx::query_as(AssertSqlSafe(format!(
                    "{people} SELECT count(*), count(*) FILTER (WHERE {found}) FROM people"
                )))
                .bind(&words)
                .fetch_one(&mut *conn)
                .await
                .context("count the people with a phone number")?;
                let rows: Vec<(String, String, Vec<String>)> =
                    sqlx::query_as(AssertSqlSafe(format!(
                        "{people} SELECT person, phone, lists FROM people WHERE {found} \
                      ORDER BY person, digits LIMIT $2 OFFSET $3"
                    )))
                    .bind(&words)
                    .bind(count.min(MOST_PEOPLE) as i64)
                    .bind(i64::try_from(from).unwrap_or(i64::MAX))
                    .fetch_all(&mut *conn)
                    .await
                    .context("read the people with a phone number")?;
                let rows = rows.into_iter();
                let person = |(person, phone, lists)| WhatsAppPerson {
                    person,
                    phone,
                    lists,
                };
                Ok(WhatsAppPart {
                    rows: rows.map(person).collect(),
                    from,
                    total: total.unsigned_abs(),
                    all: all.unsigned_abs(),
                })
            })
            .await
        })
    }
}
