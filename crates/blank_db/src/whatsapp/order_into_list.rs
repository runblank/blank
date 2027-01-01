//! An order from the catalog, as a row of the owner's list. It is written once, in the way
//! the answers of a flow are.

use anyhow::{Context, ensure};
use blank_core::FieldKind;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, PgConnection};

use super::answer_person::{WhatsAppAnswering, phone_once};
use super::answer_row::{Plan, plan};
use super::answer_value::{WhatsAppAnswerValue, WhatsAppAnswerValues};
use super::{Stored, WhatsAppAnswerList, WhatsAppBy, answer_list::answer_list, read};
use crate::edits::{HandColumn, HandDecl, apply_hand_changes_with, list_declaration};
use crate::{Database, quote_identifier};

/// What an order says, for a row of a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhatsAppOrdered {
    pub products: String,
    /// The column of the list's table that the products go into.
    pub products_in: Option<String>,
    /// The sum with nothing but digits and a point, and the sign of its currency.
    pub total: String,
    pub sign: String,
}

/// When an order came, as a column for days and one for moments hold it.
type Came = (String, String);

/// What became of an order that should be a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhatsAppOrderRow {
    Written,
    /// It is a row already, or the message is gone.
    Nothing,
    /// The list doesn't take it.
    Refused,
}

impl Database {
    /// Whether a list can hold any number of orders of the same person.
    pub fn whatsapp_takes_orders(
        &self,
        list: &str,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let (db, list) = (self.clone(), list.to_string());
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                let Some(declared) = list_declaration(&mut *conn, &list).await? else {
                    return Ok(false);
                };
                Ok(declared.can_add && phone_once(conn, &declared).await?.is_none())
            })
            .await
        })
    }

    /// Writes the order in a message into a list, once. `is_theirs` says whether a phone
    /// number is that of the person, as a row has it.
    pub fn whatsapp_order_into_list(
        &self,
        message: &str,
        list: &str,
        order: WhatsAppOrdered,
        who: WhatsAppAnswering,
        is_theirs: impl Fn(&str) -> bool + Send + Sync + 'static,
    ) -> impl Future<Output = anyhow::Result<WhatsAppOrderRow>> + Send + 'static {
        let (db, message, list) = (self.clone(), message.to_string(), list.to_string());
        self.run(async move {
            let _guard = db.inner.org_writes.lock().await;
            let came: Option<Came> = sqlx::query_as(
                "SELECT (at AT TIME ZONE $2)::date::text, at::text FROM whatsapp.messages \
                  WHERE id = $1 AND kind = 'order' AND content ->> 'saved_in' IS NULL",
            )
            .bind(&message)
            .bind(db.time_zone())
            .fetch_optional(db.core())
            .await
            .context("read an order that isn't in a list yet")?;
            let Some(came) = came else {
                return Ok(WhatsAppOrderRow::Nothing);
            };
            let planned = crate::lists::read_only(&db, async |conn| {
                let Some(known) = answer_list(&mut *conn, Some(&list), "").await? else {
                    return Ok(None);
                };
                let Some(declared) = list_declaration(&mut *conn, &list).await? else {
                    return Ok(None);
                };
                let values = values(&mut *conn, &known, declared, &order, came).await?;
                let plan = plan(conn, &list, &who, values, &is_theirs).await?;
                Ok(plan.map(|plan| (known.name, plan)))
            });
            // Where everybody has only one row, a second order would write over the first.
            let Some((name, Plan { changes, key: None })) = planned.await? else {
                return Ok(WhatsAppOrderRow::Refused);
            };
            // The row and where it is are kept together, or a second try would add another.
            let done = apply_hand_changes_with(&db, changes, async |conn, undo| {
                let made = undo.as_array().and_then(|undo| undo.first());
                let key = made.map(|made| made["key"].clone());
                let saved = json!({ "saved_in": name, "row": { "list": list, "key": key } });
                let kept = sqlx::query(
                    "UPDATE whatsapp.messages SET content = content - 'not_in' || $2 \
                      WHERE id = $1 AND content ->> 'saved_in' IS NULL",
                )
                .bind(&message)
                .bind(Stored(saved))
                .execute(conn)
                .await
                .context("keep which row an order became")?;
                ensure!(kept.rows_affected() == 1, "the order is not there any more");
                Ok(())
            });
            Ok(match done.await?.done {
                true => WhatsAppOrderRow::Written,
                false => WhatsAppOrderRow::Refused,
            })
        })
    }
}

/// Which column holds what of an order.
async fn values(
    conn: &mut PgConnection,
    list: &WhatsAppAnswerList,
    declared: HandDecl,
    order: &WhatsAppOrdered,
    (day, moment): Came,
) -> anyhow::Result<WhatsAppAnswerValues> {
    use WhatsAppAnswerValue::{Day, Text};
    let formats: Option<Value> = sqlx::query_scalar(
        "SELECT blank.list_settings(obj_description(c.oid, 'pg_class')) -> 'formats' \
           FROM pg_class c \
          WHERE c.relnamespace = 'org'::regnamespace AND c.relname = $1",
    )
    .bind(&list.id)
    .fetch_one(&mut *conn)
    .await
    .context("read how a list writes its numbers")?;
    let formats = formats.unwrap_or_default();
    let by_itself: Vec<(String, bool, bool)> = sqlx::query_as(
        "SELECT a.attname::text, a.atthasdef OR a.attidentity <> '', \
                EXISTS (SELECT 1 FROM pg_index i \
                         WHERE i.indrelid = a.attrelid AND i.indisunique AND i.indnkeyatts = 1 \
                           AND i.indkey[0] = a.attnum) \
           FROM pg_attribute a \
           JOIN pg_class c ON c.oid = a.attrelid \
          WHERE c.relnamespace = 'org'::regnamespace AND c.relname = $1 \
            AND a.attnum > 0 AND NOT a.attisdropped",
    )
    .bind(&declared.table)
    .fetch_all(&mut *conn)
    .await
    .context("read what the columns for an order do by themselves")?;
    let known = |column: &HandColumn| {
        let mut all = by_itself.iter();
        let found = all.find(|(name, ..)| *name == column.table_column);
        found.map_or((true, false), |(_, fills_itself, once)| {
            (*fills_itself, *once)
        })
    };

    let mut columns = declared.columns;
    columns.sort_by_key(|column| list.columns.iter().position(|shown| column.is(shown)));
    let total = money(&columns, &formats, &order.sign);
    let (mut values, mut dated) = (Vec::new(), false);
    for column in &columns {
        let (fills_itself, once) = known(column);
        let Some(label) = column.view_column.clone() else {
            continue;
        };
        let value = if order.products_in.as_ref() == Some(&column.table_column) {
            Text(order.products.clone())
        } else if total.is_some_and(|total| total.table_column == column.table_column) {
            Text(order.total.clone())
        } else if fills_itself {
            continue;
        } else {
            match column.spec.kind {
                FieldKind::Date | FieldKind::Moment if !dated => {
                    dated = true;
                    Day(match column.spec.kind {
                        FieldKind::Date => day.clone(),
                        _ => moment.clone(),
                    })
                }
                FieldKind::Text | FieldKind::Number if once || column.spec.required => {
                    match next_number(&mut *conn, &declared.table, column, once).await? {
                        Some(number) => Text(number),
                        None => continue,
                    }
                }
                _ => continue,
            }
        };
        values.push((label, value));
    }
    Ok(values)
}

/// The first column that holds amounts of money: one that says so, or one whose numbers are
/// written with the sign of the currency.
fn money<'a>(columns: &'a [HandColumn], formats: &Value, sign: &str) -> Option<&'a HandColumn> {
    let of = |kind| {
        let mut columns = columns.iter();
        move |fits: &dyn Fn(&HandColumn) -> bool| {
            columns.find(|column| column.spec.kind == kind && fits(column))
        }
    };
    // CA$ and A$ are mostly written with the last letter alone.
    let short = sign
        .chars()
        .next_back()
        .filter(|last| !last.is_alphanumeric());
    let with_sign = |column: &HandColumn| {
        let shown = column.view_column.as_deref().unwrap_or_default();
        let format = formats[shown].as_str().unwrap_or_default();
        format.contains(sign) || short.is_some_and(|short| format.contains(short))
    };
    of(FieldKind::Money)(&|_| true).or_else(|| of(FieldKind::Number)(&with_sign))
}

/// The number after the highest one in a column that numbers its rows, such as invoices. What
/// doesn't end in digits is passed over. Nothing when the column holds something else: one where
/// each value is there only once numbers its rows, and any other when most of it ends in digits.
async fn next_number(
    conn: &mut PgConnection,
    table: &str,
    column: &HandColumn,
    once: bool,
) -> anyhow::Result<Option<String>> {
    let (table, name) = (quote_identifier(table), &column.table_column);
    let written = match column.spec.kind {
        FieldKind::Number => format!("trunc(t.{}::numeric)::text", quote_identifier(name)),
        _ => format!("t.{}::text", quote_identifier(name)),
    };
    let sql = format!(
        "SELECT count(*) AS filled, count(x.digits) AS numbers, \
                (array_agg(x.written ORDER BY x.digits DESC NULLS LAST))[1] \
           FROM (SELECT w.written, substring(w.written FROM '\\d{{1,18}}$')::numeric AS digits \
                   FROM (SELECT {written} AS written FROM org.{table} t) w) x \
          WHERE x.written <> ''"
    );
    let (filled, numbers, highest): (i64, i64, Option<String>) = sqlx::query_as(AssertSqlSafe(sql))
        .fetch_one(conn)
        .await
        .context("look for the highest number in a list")?;
    Ok(match highest {
        Some(highest) => (once || numbers * 2 > filled)
            .then(|| after(&highest))
            .flatten(),
        None => {
            let counts = once && column.spec.required && !column.holds_name();
            counts.then(|| "1".to_string())
        }
    })
}

/// Keeps what stands before the digits, and zeros at their start.
fn after(number: &str) -> Option<String> {
    let digits = number.bytes().rev().take_while(u8::is_ascii_digit).count();
    let digits = digits.min(18);
    let (before, last) = number.split_at(number.len() - digits);
    let next = last.parse::<u64>().ok()? + 1;
    Some(format!("{before}{next:0digits$}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_number_is_written_like_the_last() {
        let next = |number: &str| after(number).unwrap_or_default();
        assert_eq!(next("1080"), "1081");
        assert_eq!(next("INV-0099"), "INV-0100");
        assert_eq!(next("2027/999"), "2027/1000");
        assert_eq!(after("none"), None);
    }
}
