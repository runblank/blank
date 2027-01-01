//! The rows of the owner's own lists that stand beside a chat, found by its phone number.

use anyhow::Context;
use blank_core::{ColumnKind, Filter, SheetRef};
use sqlx::{AssertSqlSafe, PgConnection};

use super::people::{PhoneList, phone_list};
use super::{WhatsAppBy, read};
use crate::finds::{filters_to_json, map_find_error};
use crate::lists::column_kind;
use crate::{Database, quote_identifier, sheets::sheet_kinds};

/// The most rows of one list that stand beside a chat.
const MOST_ROWS: i32 = 20;
/// The most ways of writing a phone number that are looked at.
const MOST_WAYS: i64 = 100;

/// One row that belongs to whoever a chat is with. It has no `Debug`, so that nobody's name
/// is printed by accident.
#[derive(Clone, PartialEq, Eq)]
pub struct WhatsAppRecord {
    /// What its list is called.
    pub list: String,
    /// What the row is called.
    pub name: String,
    /// The sheet its name opens.
    pub sheet: Option<SheetRef>,
    /// What stands in the columns that the list's settings name, without the empty ones.
    pub values: Vec<WhatsAppRecordValue>,
}

/// What one column of such a row holds.
#[derive(Clone, PartialEq, Eq)]
pub struct WhatsAppRecordValue {
    /// What the person calls the column.
    pub label: String,
    pub kind: ColumnKind,
    /// As the list shows it.
    pub value: String,
}

impl Database {
    /// The rows that belong to whoever has this phone number, `+` and digits, from the lists
    /// whose settings say what stands beside a chat. `is_theirs` says whether a phone number
    /// is this one, as a row has it.
    pub fn whatsapp_records(
        &self,
        phone: &str,
        is_theirs: impl Fn(&str) -> bool + Send + Sync + 'static,
    ) -> impl Future<Output = anyhow::Result<Vec<WhatsAppRecord>>> + Send + 'static {
        let (db, phone) = (self.clone(), phone.to_string());
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                let mut records = Vec::new();
                for (view, name, columns) in lists_beside(&mut *conn).await? {
                    let Some(list) = phone_list(&mut *conn, view, name).await? else {
                        continue;
                    };
                    let mut written = written_like(&mut *conn, &list, &phone).await?;
                    written.retain(|written| is_theirs(written));
                    if !written.is_empty() {
                        records.extend(rows(&mut *conn, list, written, &columns).await?);
                    }
                }
                Ok(records)
            })
            .await
        })
    }
}

/// The lists whose settings say what stands beside a chat: the view, what it is called, and
/// the columns. In the order of the top bar.
async fn lists_beside(
    conn: &mut PgConnection,
) -> anyhow::Result<Vec<(String, String, Vec<String>)>> {
    sqlx::query_as(
        "SELECT c.relname::text, coalesce(nullif(s.settings->>'name', ''), c.relname::text), \
                ARRAY(SELECT jsonb_array_elements_text(s.settings #> '{whatsapp,beside}')) \
           FROM pg_class c CROSS JOIN LATERAL \
                (SELECT blank.list_settings(obj_description(c.oid, 'pg_class')) AS settings) s \
          WHERE c.relnamespace = 'org'::regnamespace AND c.relkind IN ('r', 'p', 'v', 'm') \
            AND jsonb_typeof(s.settings #> '{whatsapp,beside}') = 'array' \
          ORDER BY CASE WHEN jsonb_typeof(s.settings->'order') = 'number' \
                        THEN (s.settings->'order')::numeric END NULLS LAST, c.relname",
    )
    .fetch_all(conn)
    .await
    .context("read which lists stand beside a chat")
}

/// The phone numbers of a list that end like this one, as they are written there. The same
/// number can be written in many ways, and two numbers can end alike.
async fn written_like(
    conn: &mut PgConnection,
    list: &PhoneList,
    phone: &str,
) -> anyhow::Result<Vec<String>> {
    let column = quote_identifier(&list.phone);
    let view = quote_identifier(&list.view);
    let sql = format!(
        "SELECT DISTINCT t.{column}::text FROM org.{view} t \
          WHERE right(regexp_replace(t.{column}::text, '\\D', '', 'g'), 6) = right($1, 6) \
          LIMIT $2"
    );
    sqlx::query_scalar(AssertSqlSafe(sql))
        .bind(phone)
        .bind(MOST_WAYS)
        .fetch_all(conn)
        .await
        .context("look for a chat's phone number in a list")
}

/// The rows of a list with one of these phone numbers, in the list's own order.
async fn rows(
    conn: &mut PgConnection,
    list: PhoneList,
    phones: Vec<String>,
    wanted: &[String],
) -> anyhow::Result<Vec<WhatsAppRecord>> {
    let kinds = sheet_kinds(&mut *conn).await?;
    let look = crate::looks::read_look(&mut *conn, &list.view).await?;
    let columns: Vec<(String, String, Option<String>)> =
        sqlx::query_as("SELECT name, kind, sheet FROM blank.list_columns($1)")
            .bind(&list.view)
            .fetch_all(&mut *conn)
            .await
            .context("read the columns of a list beside a chat")?;
    let place = |name: &str| columns.iter().position(|(column, ..)| column == name);
    let (Some(named), Some(_)) = (place(&list.person), place(&list.phone)) else {
        return Ok(Vec::new());
    };
    let mut shown = Vec::new();
    for at in wanted.iter().filter_map(|name| place(name)) {
        let (name, kind, _) = &columns[at];
        if at != named {
            shown.push((at, look.label_of(name), column_kind(kind)?));
        }
    }
    let theirs = Filter {
        column: list.phone,
        keep: phones,
        from: None,
        to: None,
    };
    type Cells = Option<Vec<Option<String>>>;
    let read: Vec<(Cells, Cells)> = sqlx::query_as(
        "SELECT cells, keys FROM blank.find_list_rows($1, $2, 0, NULL, NULL, false, \
                                                      '{}'::text[], $3::jsonb)",
    )
    .bind(&list.view)
    .bind(MOST_ROWS)
    .bind(filters_to_json(&[theirs]).to_string())
    .fetch_all(&mut *conn)
    .await
    .map_err(map_find_error)?;
    let opens = columns[named].2.clone();
    let opens = opens.filter(|kind| kinds.contains(kind));
    let record = |(cells, keys): (Cells, Cells)| {
        let cells = cells?;
        let key = keys.and_then(|keys| keys.get(named).cloned().flatten());
        let value = |(at, label, kind): &(usize, String, ColumnKind)| {
            Some(WhatsAppRecordValue {
                label: label.clone(),
                kind: *kind,
                value: cells.get(*at).cloned().flatten()?,
            })
        };
        Some(WhatsAppRecord {
            list: list.name.clone(),
            name: cells.get(named).cloned().flatten().unwrap_or_default(),
            sheet: opens
                .clone()
                .zip(key)
                .map(|(kind, key)| SheetRef { kind, key }),
            values: shown.iter().filter_map(value).collect(),
        })
    };
    Ok(read.into_iter().filter_map(record).collect())
}
