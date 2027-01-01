//! An answer of a flow, in the shape that a column of the owner's list has.

use anyhow::Context;
use blank_core::FieldKind;
use serde_json::Value;
use sqlx::{AssertSqlSafe, PgConnection};

use crate::{
    edits::{HandColumn, link_target},
    quote_identifier,
};

/// One answer, for a column of a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WhatsAppAnswerValue {
    Text(String),
    /// A day, written like 2027-01-31.
    Day(String),
    Yes(bool),
    /// Where a file lies in the workspace's files folder.
    File(String),
}

/// The answers for a list, each with the column it belongs in.
pub type WhatsAppAnswerValues = Vec<(String, WhatsAppAnswerValue)>;

/// An answer as a column holds it. Nothing when it can't be one of its values.
pub(super) async fn value(
    conn: &mut PgConnection,
    table: &str,
    column: &HandColumn,
    answer: &WhatsAppAnswerValue,
) -> anyhow::Result<Option<Value>> {
    use WhatsAppAnswerValue::*;
    let text = match answer {
        Text(text) | Day(text) | File(text) => text.trim().to_string(),
        Yes(yes) => if *yes { "Yes" } else { "No" }.to_string(),
    };
    Ok(match (column.spec.kind, answer) {
        (FieldKind::File, File(path)) => Some(path.as_str().into()),
        (FieldKind::File, _) | (_, File(_)) => None,
        (FieldKind::Number | FieldKind::Money | FieldKind::Percent, _) => number(&text),
        (FieldKind::Date | FieldKind::Moment, Day(day)) => Some(day.as_str().into()),
        (FieldKind::Date | FieldKind::Moment, _) => None,
        (FieldKind::Flag, Yes(yes)) => Some((*yes).into()),
        (FieldKind::Flag, _) => match text.to_lowercase().as_str() {
            "yes" | "true" => Some(true.into()),
            "no" | "false" => Some(false.into()),
            _ => None,
        },
        (FieldKind::Choice, _) => {
            let same = |choice: &&String| choice.to_lowercase() == text.to_lowercase();
            match column.spec.choices.iter().find(same) {
                Some(choice) => Some(choice.as_str().into()),
                None if takes_any_text(conn, table, column).await? => Some(text.into()),
                None => None,
            }
        }
        (FieldKind::Link, _) => linked(conn, table, column, &text).await?,
        _ => Some(text.into()),
    })
}

/// Whether a column with choices can also hold other words, so that an answer isn't lost.
async fn takes_any_text(
    conn: &mut PgConnection,
    table: &str,
    column: &HandColumn,
) -> anyhow::Result<bool> {
    let takes: Option<bool> = sqlx::query_scalar(
        "SELECT t.typcategory = 'S' AND NOT EXISTS ( \
                    SELECT 1 FROM pg_constraint k \
                     WHERE k.conrelid = a.attrelid AND k.contype = 'c' AND a.attnum = ANY (k.conkey)) \
           FROM pg_attribute a \
           JOIN pg_class c ON c.oid = a.attrelid AND c.relnamespace = 'org'::regnamespace \
           JOIN pg_type t ON t.oid = a.atttypid \
          WHERE c.relname = $1 AND a.attname = $2",
    )
    .bind(table)
    .bind(&column.table_column)
    .fetch_optional(conn)
    .await
    .context("ask what a column with choices can hold")?;
    Ok(takes.unwrap_or(false))
}

fn number(text: &str) -> Option<Value> {
    let plain: String = text.chars().filter(|c| !matches!(c, ',' | ' ')).collect();
    let digits = plain.trim_start_matches(['-', '+']);
    let is_number = digits.chars().all(|c| c.is_ascii_digit() || c == '.')
        && digits.chars().any(|c| c.is_ascii_digit())
        && digits.matches('.').count() <= 1;
    is_number.then(|| plain.trim_start_matches('+').into())
}

/// The key of the one row that is called this, for a column that points at it.
async fn linked(
    conn: &mut PgConnection,
    table: &str,
    column: &HandColumn,
    text: &str,
) -> anyhow::Result<Option<Value>> {
    let label = column.label.as_deref();
    let target = link_target(&mut *conn, table, &column.table_column, label).await?;
    let Some(target) = target else {
        return Ok(None);
    };
    let sql = format!(
        "SELECT to_jsonb(t.{}) FROM org.{} t WHERE lower(t.{}::text) = lower($1) LIMIT 2",
        quote_identifier(&target.key_column),
        quote_identifier(&target.table),
        quote_identifier(&target.label_column),
    );
    let mut found: Vec<Value> = sqlx::query_scalar(AssertSqlSafe(sql))
        .bind(text)
        .fetch_all(conn)
        .await
        .context("look for what an answer names")?;
    Ok((found.len() == 1).then(|| found.remove(0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_number_goes_into_a_column_of_numbers() {
        let read = |text: &str| number(text).and_then(|value| value.as_str().map(str::to_string));
        assert_eq!(read("1,250.50").as_deref(), Some("1250.50"));
        assert_eq!(read("-3").as_deref(), Some("-3"));
        for no in ["", "ten", "10 by 12", "1.2.3", "-", "."] {
            assert_eq!(read(no), None, "{no}");
        }
    }
}
