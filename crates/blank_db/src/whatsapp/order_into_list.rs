//! An order from the catalog, as a row of the owner's list. It is written once, in the way
//! the answers of a flow are.

use anyhow::{Context, ensure};
use blank_core::FieldKind;
use serde_json::{Value, json};
use sqlx::PgConnection;

use super::answer_person::{WhatsAppAnswering, phone_once};
use super::answer_row::{Plan, plan};
use super::answer_value::{WhatsAppAnswerValue, WhatsAppAnswerValues};
use super::{Stored, WhatsAppAnswerList, WhatsAppBy, answer_list::answer_list, read};
use crate::Database;
use crate::edits::{HandColumn, HandDecl, apply_hand_changes_with, list_declaration};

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
    /// number is that of the person, as a row has it. Gives whether it was written now.
    pub fn whatsapp_order_into_list(
        &self,
        message: &str,
        list: &str,
        order: WhatsAppOrdered,
        who: WhatsAppAnswering,
        is_theirs: impl Fn(&str) -> bool + Send + Sync + 'static,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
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
                return Ok(false);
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
                return Ok(false);
            };
            // The row and where it is are kept together, or a second try would add another.
            let done = apply_hand_changes_with(&db, changes, async |conn, undo| {
                let made = undo.as_array().and_then(|undo| undo.first());
                let key = made.map(|made| made["key"].clone());
                let saved = json!({ "saved_in": name, "row": { "list": list, "key": key } });
                let kept = sqlx::query(
                    "UPDATE whatsapp.messages SET content = content || $2 \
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
            Ok(done.await?.done)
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
    let fill_themselves: Vec<String> = sqlx::query_scalar(
        "SELECT a.attname::text FROM pg_attribute a JOIN pg_class c ON c.oid = a.attrelid \
          WHERE c.relnamespace = 'org'::regnamespace AND c.relname = $1 \
            AND (a.atthasdef OR a.attidentity <> '')",
    )
    .bind(&declared.table)
    .fetch_all(&mut *conn)
    .await
    .context("read which columns for an order fill themselves")?;

    let mut columns = declared.columns;
    columns.sort_by_key(|column| list.columns.iter().position(|shown| column.is(shown)));
    let total = money(&columns, &formats, &order.sign);
    let (mut values, mut dated) = (Vec::new(), false);
    for column in &columns {
        let Some(label) = column.view_column.clone() else {
            continue;
        };
        let value = if order.products_in.as_ref() == Some(&column.table_column) {
            Text(order.products.clone())
        } else if total.is_some_and(|total| total.table_column == column.table_column) {
            Text(order.total.clone())
        } else if fill_themselves.contains(&column.table_column) {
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
