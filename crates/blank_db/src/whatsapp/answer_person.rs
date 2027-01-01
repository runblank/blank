//! Who filled in a flow, in the owner's lists: their row by their phone number, and what a new
//! row says about them.

use anyhow::Context;
use blank_core::FieldKind;
use serde_json::{Map, Value, json};
use sqlx::{AssertSqlSafe, PgConnection};

use crate::{
    edits::{HandColumn, HandDecl, link_target, list_declaration, table_key_columns},
    quote_identifier, quote_literal,
};

/// Who filled it in. It has no `Debug`, so that it is never printed by accident.
#[derive(Clone)]
pub struct WhatsAppAnswering {
    pub person: String,
    /// `+` and digits.
    pub phone: Option<String>,
}

impl HandColumn {
    /// Whether the list shows it under this name.
    pub(super) fn is(&self, label: &str) -> bool {
        self.view_column.as_deref() == Some(label)
    }

    /// Whether its own name says that it holds the name of somebody or something.
    pub(super) fn holds_name(&self) -> bool {
        self.name_of("").is_some()
    }

    /// As much of somebody's name as it is for, when its own name says that it holds one.
    fn name_of<'a>(&self, person: &'a str) -> Option<&'a str> {
        let shown = self.view_column.as_deref().unwrap_or_default();
        let whole = format!("{shown} {}", self.table_column).to_lowercase();
        let (first, last) = person.split_once(' ').unwrap_or((person, person));
        match whole.contains("name") {
            true if whole.contains("first") => Some(first),
            true if whole.contains("last") => Some(last.trim()),
            true => Some(person),
            false => None,
        }
    }
}

/// Writes who it was into the list's own columns for that: the phone number, and the name
/// into the column that names a row. What they answered themselves stays.
pub(super) fn fill_in(
    declared: &HandDecl,
    shown: &[String],
    who: &WhatsAppAnswering,
    row: &mut Map<String, Value>,
) {
    let phone = declared
        .columns
        .iter()
        .find(|column| column.spec.kind == FieldKind::Phone);
    let names = shown
        .iter()
        .find(|shown| !phone.is_some_and(|phone| phone.is(shown)));
    if let (Some(column), Some(phone)) = (phone, &who.phone) {
        row.entry(column.table_column.clone())
            .or_insert_with(|| phone.as_str().into());
    }
    let person = who.person.trim();
    if person.is_empty() {
        return;
    }
    for column in &declared.columns {
        if column.spec.kind != FieldKind::Text || row.contains_key(&column.table_column) {
            continue;
        }
        let names_it = names.is_some_and(|names| column.is(names));
        let name = match column.name_of(person) {
            Some(name) if names_it || column.spec.required => name,
            None if names_it => person,
            _ => continue,
        };
        row.insert(column.table_column.clone(), name.into());
    }
}

/// The key of the person's own row, in a list that has every phone number only once.
pub(super) async fn only_row(
    conn: &mut PgConnection,
    declared: &HandDecl,
    who: &WhatsAppAnswering,
    is_theirs: &impl Fn(&str) -> bool,
) -> anyhow::Result<Option<Value>> {
    match phone_once(&mut *conn, declared).await? {
        Some(phone) => their_row(conn, &declared.table, phone, who, is_theirs).await,
        None => Ok(None),
    }
}

/// The column with phone numbers, in a list that has every number only once.
pub(super) async fn phone_once<'a>(
    conn: &mut PgConnection,
    declared: &'a HandDecl,
) -> anyhow::Result<Option<&'a str>> {
    let mut columns = declared.columns.iter();
    let Some(phone) = columns.find(|column| column.spec.kind == FieldKind::Phone) else {
        return Ok(None);
    };
    let once: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pg_index i \
           JOIN pg_class c ON c.oid = i.indrelid \
           JOIN pg_attribute a ON a.attrelid = c.oid AND a.attname = $2 \
          WHERE c.relnamespace = 'org'::regnamespace AND c.relname = $1 \
            AND i.indisunique AND i.indnkeyatts = 1 AND i.indkey[0] = a.attnum)",
    )
    .bind(&declared.table)
    .bind(&phone.table_column)
    .fetch_one(&mut *conn)
    .await
    .context("ask whether a phone number stands only once in a list")?;
    Ok(once.then_some(&phone.table_column))
}

/// The key of the first row of a table with the person's phone number.
async fn their_row(
    conn: &mut PgConnection,
    table: &str,
    phone: &str,
    who: &WhatsAppAnswering,
    is_theirs: &impl Fn(&str) -> bool,
) -> anyhow::Result<Option<Value>> {
    let Some(number) = &who.phone else {
        return Ok(None);
    };
    let keys = table_key_columns(&mut *conn, table).await?;
    let list: Vec<String> = keys
        .iter()
        .map(|key| format!("{}, t.{}", quote_literal(key), quote_identifier(key)))
        .collect();
    if list.is_empty() {
        return Ok(None);
    }
    let (table, phone) = (quote_identifier(table), quote_identifier(phone));
    // The same number can be written in many ways, and two numbers can end alike.
    let sql = format!(
        "SELECT t.{phone}::text, jsonb_build_object({}) FROM org.{table} t \
          WHERE right(regexp_replace(t.{phone}::text, '\\D', '', 'g'), 6) = right($1, 6) \
          ORDER BY 2 LIMIT 100",
        list.join(", ")
    );
    let found: Vec<(String, Value)> = sqlx::query_as(AssertSqlSafe(sql))
        .bind(number)
        .fetch_all(conn)
        .await
        .context("look for a person by their phone number")?;
    let mut found = found.into_iter();
    Ok(found
        .find(|(written, _)| is_theirs(written))
        .map(|(_, key)| key))
}

/// The person that a linked column points at: their row in a list with phone numbers, or a new
/// one there. Gives the value of the column, and what adds them.
pub(super) async fn person_behind(
    conn: &mut PgConnection,
    declared: &HandDecl,
    column: &HandColumn,
    who: &WhatsAppAnswering,
    is_theirs: &impl Fn(&str) -> bool,
) -> anyhow::Result<Option<(Value, Option<Value>)>> {
    let label = column.label.as_deref();
    let target = link_target(&mut *conn, &declared.table, &column.table_column, label).await?;
    let (Some(target), true) = (target, who.phone.is_some()) else {
        return Ok(None);
    };
    let Some((list, people, phone)) = people_in(&mut *conn, &target.table).await? else {
        return Ok(None);
    };
    let theirs = their_row(&mut *conn, &people.table, &phone, who, is_theirs);
    if let Some(mut key) = theirs.await? {
        let key = key[&target.key_column].take();
        return Ok((!key.is_null()).then_some((key, None)));
    }
    if !people.can_add {
        return Ok(None);
    }
    let shown: Vec<String> = sqlx::query_scalar("SELECT name FROM blank.list_columns($1)")
        .bind(&list)
        .fetch_all(&mut *conn)
        .await
        .context("read the columns of a list of people")?;
    let mut row = Map::new();
    fill_in(&people, &shown, who, &mut row);
    let add = json!({ "op": "insert", "table": people.table, "as": "person", "row": row });
    let key = json!({ "$ref": format!("person.{}", target.key_column) });
    Ok(Some((key, Some(add))))
}

/// The list of the people in a table, and the column of the table with their phone numbers.
async fn people_in(
    conn: &mut PgConnection,
    table: &str,
) -> anyhow::Result<Option<(String, HandDecl, String)>> {
    let lists: Vec<String> = sqlx::query_scalar("SELECT id FROM blank.list_ids()")
        .fetch_all(&mut *conn)
        .await
        .context("read the lists to look for a person")?;
    for list in lists {
        let Some(people) = list_declaration(&mut *conn, &list).await? else {
            continue;
        };
        let mut columns = people.columns.iter();
        let phone = columns.find(|column| column.spec.kind == FieldKind::Phone);
        let phone = phone.filter(|_| people.table == table);
        if let Some(phone) = phone.map(|phone| phone.table_column.clone()) {
            return Ok(Some((list, people, phone)));
        }
    }
    Ok(None)
}

/// The columns that a new row must have and that only an answer can fill: neither the database
/// nor what is known about the person does.
pub(super) async fn only_answered(
    conn: &mut PgConnection,
    declared: &HandDecl,
    shown: &[String],
) -> anyhow::Result<Vec<String>> {
    let mut columns = declared.columns.iter();
    let phone = columns.find(|column| column.spec.kind == FieldKind::Phone);
    let phone = phone.and_then(|phone| phone.view_column.as_ref());
    let names = shown.iter().find(|shown| Some(*shown) != phone);
    let (mut needed, mut has_person) = (Vec::new(), false);
    for column in &declared.columns {
        let Some(called) = &column.view_column else {
            continue;
        };
        let known = match column.spec.kind {
            FieldKind::Phone => Some(called) == phone,
            FieldKind::Text => Some(called) == names || column.name_of("").is_some(),
            // Only one column gets the person.
            FieldKind::Link if !has_person => {
                let label = column.label.as_deref();
                let of = (&declared.table, &column.table_column);
                let people = match link_target(&mut *conn, of.0, of.1, label).await? {
                    Some(target) => people_in(&mut *conn, &target.table).await?,
                    None => None,
                };
                has_person = people.is_some_and(|(_, people, _)| people.can_add);
                has_person
            }
            _ => false,
        };
        if column.spec.required && !known {
            needed.push(called.clone());
        }
    }
    Ok(needed)
}
