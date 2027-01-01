//! What somebody filled in, as a row of the owner's list. It is written the way a person
//! changes a list by hand, so it stands in the history and can be undone.

use anyhow::{Context, ensure};
use serde_json::{Map, Value, json};
use sqlx::PgConnection;

use super::WhatsAppFlowAnswer;
use super::answer_value::{WhatsAppAnswerValues, value};
use super::answers::of_message;
use crate::Database;
use crate::edits::{apply_hand_changes_with, list_declaration};

impl Database {
    /// Writes the answers of a message into a list, once. `values` sorts them by the columns
    /// of the list. Gives whether the list has them now.
    pub fn whatsapp_answers_into_list(
        &self,
        message: &str,
        list: &str,
        values: impl FnOnce(&WhatsAppFlowAnswer) -> WhatsAppAnswerValues + Send + 'static,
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
            let plan = crate::lists::read_only(&db, async |conn| plan(conn, &list, values).await);
            let Some(changes) = plan.await? else {
                return Ok(false);
            };
            // The row and where it is are kept together, or a second try would add another.
            let done = apply_hand_changes_with(&db, changes, async |conn, undo| {
                let made = undo.as_array().and_then(|undo| undo.first());
                let key = made.map(|made| made["key"].clone());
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
}

async fn answers(db: &Database, message: &str) -> anyhow::Result<Option<WhatsAppFlowAnswer>> {
    let mut conn = db.core().acquire().await.context("take a connection")?;
    of_message(&mut conn, message, false).await
}

/// Works out what to write. Nothing when the list doesn't let anybody add a row.
async fn plan(
    conn: &mut PgConnection,
    list: &str,
    values: WhatsAppAnswerValues,
) -> anyhow::Result<Option<Vec<Value>>> {
    let Some(declared) = list_declaration(&mut *conn, list).await? else {
        return Ok(None);
    };
    let mut row = Map::new();
    for (label, answer) in &values {
        // A column that the list doesn't have any more is left out.
        if let Some(column) = declared
            .columns
            .iter()
            .find(|column| column.view_column.as_ref() == Some(label))
            && let Some(value) = value(&mut *conn, &declared.table, column, answer).await?
        {
            row.insert(column.table_column.clone(), value);
        }
    }
    if !declared.can_add || row.is_empty() {
        return Ok(None);
    }
    let add = json!({ "op": "insert", "table": declared.table, "row": row });
    Ok(Some(vec![add]))
}
