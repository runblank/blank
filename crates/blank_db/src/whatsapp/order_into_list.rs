//! An order from the catalog, as a row of the owner's list. It is written once, in the way
//! the answers of a flow are.

use anyhow::{Context, ensure};
use serde_json::json;

use super::answer_person::{WhatsAppAnswering, phone_once};
use super::answer_row::{Plan, plan};
use super::answer_value::{WhatsAppAnswerValue, WhatsAppAnswerValues};
use super::{Stored, WhatsAppBy, answer_list::answer_list, read};
use crate::Database;
use crate::edits::{HandDecl, apply_hand_changes_with, list_declaration};

/// What an order says, for a row of a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhatsAppOrdered {
    pub products: String,
    /// The column of the list's table that the products go into.
    pub products_in: Option<String>,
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
            let waits: Option<String> = sqlx::query_scalar(
                "SELECT id FROM whatsapp.messages \
                  WHERE id = $1 AND kind = 'order' AND content ->> 'saved_in' IS NULL",
            )
            .bind(&message)
            .fetch_optional(db.core())
            .await
            .context("read an order that isn't in a list yet")?;
            if waits.is_none() {
                return Ok(false);
            }
            let planned = crate::lists::read_only(&db, async |conn| {
                let Some(known) = answer_list(&mut *conn, Some(&list), "").await? else {
                    return Ok(None);
                };
                let Some(declared) = list_declaration(&mut *conn, &list).await? else {
                    return Ok(None);
                };
                let values = values(&declared, &order);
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
fn values(declared: &HandDecl, order: &WhatsAppOrdered) -> WhatsAppAnswerValues {
    let mut columns = declared.columns.iter();
    let holds = columns.find(|column| order.products_in.as_ref() == Some(&column.table_column));
    let label = holds.and_then(|column| column.view_column.clone());
    let products = WhatsAppAnswerValue::Text(order.products.clone());
    label.map(|label| (label, products)).into_iter().collect()
}
