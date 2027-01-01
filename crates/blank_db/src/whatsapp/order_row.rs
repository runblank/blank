//! The row of the owner's list that an order belongs to, and the column of it that says how far
//! the order is.

use std::sync::Arc;

use anyhow::Context;
use blank_core::FieldKind;
use serde_json::{Map, Value, json};
use sqlx::{AssertSqlSafe, PgConnection};

use super::{WhatsAppPayment, answer_list::answer_list};
use crate::{
    edits::{HandColumn, HandDecl, list_declaration, table_key_columns},
    quote_identifier, quote_literal,
};

/// Where the row of an order is looked for.
#[derive(Clone)]
pub struct WhatsAppOrderList {
    /// The id or the name of the list that the owner saves orders in.
    pub orders_go_to: Option<String>,
    /// Whether a phone number, as a row has it, is that of the customer.
    pub is_theirs: Arc<dyn Fn(&str) -> bool + Send + Sync>,
}

/// The row of an order, and what changes in it. Nothing when it says the same already, or when
/// no column of the list has such a word.
pub(super) struct OrderRow {
    pub(super) list: String,
    pub(super) key: Value,
    pub(super) change: Option<Value>,
}

/// Finds the row of an order. In the list that orders are saved in, the order's number is
/// enough. In every other one the customer has to be the same too.
pub(super) async fn order_row(
    conn: &mut PgConnection,
    payment: &WhatsAppPayment,
    words: &[&str],
    of: &WhatsAppOrderList,
) -> anyhow::Result<Option<OrderRow>> {
    if let (Some(list), Some(key)) = (&payment.list, &payment.row) {
        let Some(declared) = list_declaration(&mut *conn, list).await? else {
            return Ok(None);
        };
        let change = change(&mut *conn, &declared, &key.0, words).await?;
        let (list, key) = (list.clone(), key.0.clone());
        return Ok(Some(OrderRow { list, key, change }));
    }
    let saved_in = match &of.orders_go_to {
        Some(list) => answer_list(&mut *conn, Some(list), list).await?,
        None => None,
    };
    let saved_in = saved_in.map(|list| list.id);
    let mut lists: Vec<String> = sqlx::query_scalar("SELECT id FROM blank.list_ids()")
        .fetch_all(&mut *conn)
        .await
        .context("read the lists to look for an order")?;
    lists.sort_by_key(|list| Some(list) != saved_in.as_ref());
    for list in lists {
        let for_orders = Some(&list) == saved_in.as_ref();
        let Some(declared) = list_declaration(&mut *conn, &list).await? else {
            continue;
        };
        let found = with_number(&mut *conn, &declared, &payment.order_number).await?;
        let [(key, phone)] = found.as_slice() else {
            continue;
        };
        let phone = phone.as_deref().filter(|phone| !phone.trim().is_empty());
        let fits = phone.map_or(for_orders, |phone| (of.is_theirs)(phone));
        if fits {
            let (key, change) = (key.clone(), change(conn, &declared, key, words).await?);
            return Ok(Some(OrderRow { list, key, change }));
        }
    }
    Ok(None)
}

/// The first rows with this order number in one of their columns with words, or in one that
/// numbers the rows, each by its key and with its phone number.
async fn with_number(
    conn: &mut PgConnection,
    declared: &HandDecl,
    number: &str,
) -> anyhow::Result<Vec<(Value, Option<String>)>> {
    let keys = table_key_columns(&mut *conn, &declared.table).await?;
    let of_kind = |kind: FieldKind| {
        let columns = declared.columns.iter();
        columns.filter(move |column| column.spec.kind == kind)
    };
    let once: Vec<String> = sqlx::query_scalar(
        "SELECT a.attname::text FROM pg_index i \
           JOIN pg_class c ON c.oid = i.indrelid \
           JOIN pg_attribute a ON a.attrelid = i.indrelid AND a.attnum = i.indkey[0] \
          WHERE c.relnamespace = 'org'::regnamespace AND c.relname = $1 \
            AND i.indisunique AND i.indnkeyatts = 1",
    )
    .bind(&declared.table)
    .fetch_all(&mut *conn)
    .await
    .context("read which columns hold everything only once")?;
    let words = of_kind(FieldKind::Text)
        .map(|column| format!("t.{}::text = $1", quote_identifier(&column.table_column)));
    let numbers = of_kind(FieldKind::Number)
        .filter(|column| once.contains(&column.table_column))
        .map(|column| quote_identifier(&column.table_column))
        .map(|column| format!("trim_scale(t.{column}::numeric)::text = $1"));
    let same: Vec<String> = words.chain(numbers).collect();
    if keys.is_empty() || same.is_empty() {
        return Ok(Vec::new());
    }
    let phone = of_kind(FieldKind::Phone).next().map_or_else(
        || "NULL".to_string(),
        |column| format!("t.{}::text", quote_identifier(&column.table_column)),
    );
    let sql = format!(
        "SELECT {}, {phone} FROM org.{} t WHERE {} LIMIT 2",
        key_of(&keys),
        quote_identifier(&declared.table),
        same.join(" OR ")
    );
    sqlx::query_as(AssertSqlSafe(sql))
        .bind(number)
        .fetch_all(conn)
        .await
        .context("look for the row of an order")
}

fn key_of(keys: &[String]) -> String {
    let parts = keys.iter();
    let parts: Vec<String> = parts
        .map(|key| format!("{}, t.{}", quote_literal(key), quote_identifier(key)))
        .collect();
    format!("jsonb_build_object({})", parts.join(", "))
}

/// What to write so that the row says these words, as far as it has a column for them.
async fn change(
    conn: &mut PgConnection,
    declared: &HandDecl,
    key: &Value,
    words: &[&str],
) -> anyhow::Result<Option<Value>> {
    let mut set = Map::new();
    for word in words {
        let says = |column: &HandColumn| Some((column.table_column.clone(), says(column, word)?));
        let mut fits = declared.columns.iter().filter_map(says);
        // With two columns that could say it, only the owner knows which one is meant.
        if let (Some((column, value)), None) = (fits.next(), fits.next()) {
            set.insert(column, value);
        }
    }
    if set.is_empty() {
        return Ok(None);
    }
    let keys = table_key_columns(&mut *conn, &declared.table).await?;
    let sql = format!(
        "SELECT to_jsonb(t) FROM org.{} t WHERE {} = $1",
        quote_identifier(&declared.table),
        key_of(&keys)
    );
    let now: Option<Value> = sqlx::query_scalar(AssertSqlSafe(sql))
        .bind(key)
        .fetch_optional(conn)
        .await
        .context("read the row of an order")?;
    // The owner may have deleted it.
    let Some(now) = now else {
        return Ok(None);
    };
    set.retain(|column, value| now[column.as_str()] != *value);
    Ok((!set.is_empty())
        .then(|| json!({ "op": "update", "table": declared.table, "key": key, "set": set })))
}

/// What a column holds when it says this word: the word among its choices, or a yes when the
/// column itself is called that.
fn says(column: &HandColumn, word: &str) -> Option<Value> {
    let same = |known: &str| known.trim().to_lowercase() == word.to_lowercase();
    match column.spec.kind {
        FieldKind::Choice => {
            let mut choices = column.spec.choices.iter();
            let choice = choices.find(|choice| same(choice))?;
            Some(choice.as_str().into())
        }
        FieldKind::Flag => same(column.view_column.as_deref()?).then(|| true.into()),
        _ => None,
    }
}
