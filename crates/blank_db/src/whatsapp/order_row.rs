//! The row of the owner's list that an order belongs to.

use std::sync::Arc;

use anyhow::Context;
use blank_core::FieldKind;
use serde_json::Value;
use sqlx::{AssertSqlSafe, PgConnection};

use super::{WhatsAppPayment, answer_list::answer_list};
use crate::{
    edits::{HandDecl, list_declaration, table_key_columns},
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

/// The row of an order.
pub(super) struct OrderRow {
    pub(super) list: String,
    pub(super) key: Value,
}

/// Finds the row of an order. In the list that orders are saved in, the order's number is
/// enough. In every other one the customer has to be the same too.
pub(super) async fn order_row(
    conn: &mut PgConnection,
    payment: &WhatsAppPayment,
    of: &WhatsAppOrderList,
) -> anyhow::Result<Option<OrderRow>> {
    if let (Some(list), Some(key)) = (&payment.list, &payment.row) {
        let (list, key) = (list.clone(), key.0.clone());
        return Ok(Some(OrderRow { list, key }));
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
            let key = key.clone();
            return Ok(Some(OrderRow { list, key }));
        }
    }
    Ok(None)
}

/// The first rows with this order number in one of their columns with words, each by its key and
/// with its phone number.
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
    let same: Vec<String> = of_kind(FieldKind::Text)
        .map(|column| format!("t.{}::text = $1", quote_identifier(&column.table_column)))
        .collect();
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
