//! What somebody filled in, as a row of the owner's list. It is written the way a person
//! changes a list by hand, so it stands in the history and can be undone.

use anyhow::{Context, ensure};
use blank_core::FieldKind;
use serde_json::{Map, Value, json};
use sqlx::PgConnection;

use super::WhatsAppFlowAnswer;
use super::answer_person::{WhatsAppAnswering, fill_in, only_row, person_behind};
use super::answer_value::{WhatsAppAnswerValue, WhatsAppAnswerValues, value};
use super::answers::of_message;
use crate::Database;
use crate::edits::{apply_hand_changes_with, list_declaration};

/// What is written into a list.
pub(super) struct Plan {
    pub(super) changes: Vec<Value>,
    /// The row that changes, when it is there already.
    pub(super) key: Option<Value>,
}

impl Database {
    /// Writes the answers of a message into a list, once. `values` sorts them by the columns
    /// of the list, and `is_theirs` says whether a phone number is that of the person, as a
    /// row has it. Gives whether the list has them now.
    pub fn whatsapp_answers_into_list(
        &self,
        message: &str,
        list: &str,
        who: WhatsAppAnswering,
        values: impl FnOnce(&WhatsAppFlowAnswer) -> WhatsAppAnswerValues + Send + 'static,
        is_theirs: impl Fn(&str) -> bool + Send + Sync + 'static,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let (db, message, list) = (self.clone(), message.to_string(), list.to_string());
        self.run(async move {
            let _guard = db.inner.org_writes.lock().await;
            let Some(kept) = answers(&db, &message).await? else {
                return Ok(false);
            };
            if kept.row.is_some() {
                return Ok(true);
            }
            let values = values(&kept);
            let plan = crate::lists::read_only(&db, async |conn| {
                plan(conn, &list, &who, values, &is_theirs).await
            });
            let Some(Plan { changes, key }) = plan.await? else {
                return Ok(false);
            };
            // The row and where it is are kept together, or a second try would add another.
            let done = apply_hand_changes_with(&db, changes, async |conn, undo| {
                let made = undo.as_array().and_then(|undo| undo.first());
                let key = key.or_else(|| Some(made?["key"].clone()));
                let kept = sqlx::query(
                    "UPDATE whatsapp.flow_answers SET row = $2, list = $3 WHERE message = $1",
                )
                .bind(&message)
                .bind(key)
                .bind(&list)
                .execute(conn)
                .await
                .context("keep which row an answer became")?;
                ensure!(
                    kept.rows_affected() == 1,
                    "the answer is not there any more"
                );
                Ok(())
            });
            Ok(done.await?.done)
        })
    }

    /// Writes a file that came later into the row that its answers became, when nothing stands
    /// there yet.
    pub fn whatsapp_answer_file_into_list(
        &self,
        message: &str,
        column: &str,
        path: &str,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let (db, message) = (self.clone(), message.to_string());
        let (column, path) = (column.to_string(), path.to_string());
        self.run(async move {
            let _guard = db.inner.org_writes.lock().await;
            let kept = answers(&db, &message).await?;
            let Some((Some(row), Some(list))) = kept.map(|kept| (kept.row, kept.list)) else {
                return Ok(false);
            };
            let change = crate::lists::read_only(&db, async |conn| {
                let Some(declared) = list_declaration(&mut *conn, &list).await? else {
                    return Ok(None);
                };
                let Some(column) = declared.columns.iter().find(|known| known.is(&column)) else {
                    return Ok(None);
                };
                let value = value(
                    conn,
                    &declared.table,
                    column,
                    &WhatsAppAnswerValue::File(path),
                )
                .await?;
                let (name, empty) = (&column.table_column, Value::Null);
                Ok(value.map(|value| {
                    json!({
                        "op": "update", "table": declared.table, "key": row.0,
                        "set": { name: value }, "expect": { name: empty },
                    })
                }))
            });
            let Some(change) = change.await? else {
                return Ok(false);
            };
            let done = apply_hand_changes_with(&db, vec![change], async |_, _| Ok(()));
            Ok(done.await?.done)
        })
    }
}

async fn answers(db: &Database, message: &str) -> anyhow::Result<Option<WhatsAppFlowAnswer>> {
    let mut conn = db.core().acquire().await.context("take a connection")?;
    of_message(&mut conn, message, false).await
}

/// Works out what to write. Nothing when the list doesn't let anybody add a row.
pub(super) async fn plan(
    conn: &mut PgConnection,
    list: &str,
    who: &WhatsAppAnswering,
    values: WhatsAppAnswerValues,
    is_theirs: &impl Fn(&str) -> bool,
) -> anyhow::Result<Option<Plan>> {
    let Some(declared) = list_declaration(&mut *conn, list).await? else {
        return Ok(None);
    };
    let mut row = Map::new();
    for (label, answer) in &values {
        // A column that the list doesn't have any more is left out.
        if let Some(column) = declared.columns.iter().find(|column| column.is(label))
            && let Some(value) = value(&mut *conn, &declared.table, column, answer).await?
        {
            row.insert(column.table_column.clone(), value);
        }
    }
    if let Some(key) = only_row(&mut *conn, &declared, who, is_theirs).await? {
        let row_is_empty = row.is_empty();
        let change = json!({
            "op": "update", "table": declared.table, "key": key, "set": row,
        });
        return Ok((!row_is_empty).then_some(Plan {
            changes: vec![change],
            key: Some(key),
        }));
    }
    if !declared.can_add {
        return Ok(None);
    }
    let mut changes = Vec::new();
    for column in &declared.columns {
        let linked = column.spec.kind == FieldKind::Link;
        if linked && !row.contains_key(&column.table_column) {
            let person = person_behind(&mut *conn, &declared, column, who, is_theirs).await?;
            if let Some((value, added)) = person {
                row.insert(column.table_column.clone(), value);
                changes.extend(added);
                break;
            }
        }
    }
    let shown: Vec<String> = sqlx::query_scalar("SELECT name FROM blank.list_columns($1)")
        .bind(list)
        .fetch_all(&mut *conn)
        .await
        .context("read the columns of the list for answers")?;
    fill_in(&declared, &shown, who, &mut row);
    if row.is_empty() {
        return Ok(None);
    }
    let table = &declared.table;
    changes.push(json!({ "op": "insert", "table": table, "row": row }));
    Ok(Some(Plan { changes, key: None }))
}
