//! New columns in one of the owner's lists, for answers that had none so far. The list's table
//! and its view get them together, as one change that can be undone.

use anyhow::Context;
use blank_core::FieldKind;
use serde_json::{Value, json};
use sqlx::PgConnection;

use super::{WhatsAppBy, read};
use crate::{Database, MigrationProposal, Outcome, quote_identifier, quote_literal};

/// The most bytes of a question that go into the name of its column in the table.
const LONGEST: usize = 48;

/// A column that a list gets: how the list calls it and what it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhatsAppNewColumn {
    pub name: String,
    pub kind: FieldKind,
}

/// A list as Postgres keeps it.
struct Kept {
    /// `v` for a view and `r` for a table.
    relation: String,
    reads: Option<String>,
    /// Its comment, which holds its settings.
    comment: String,
    options: Option<Vec<String>>,
    /// The sentences that give others their rights to it again.
    grants: Vec<String>,
    /// Every name that a column of its tables has already.
    taken: Vec<String>,
}

async fn kept(conn: &mut PgConnection, list: &str) -> anyhow::Result<Option<Kept>> {
    type Row = (
        String,
        Option<String>,
        String,
        Option<Vec<String>>,
        Vec<String>,
        Vec<String>,
    );
    let row: Option<Row> = sqlx::query_as(
        "SELECT c.relkind::text AS relation, \
                CASE c.relkind WHEN 'v' THEN pg_get_viewdef(c.oid, true) END AS reads, \
                obj_description(c.oid, 'pg_class') AS comment, \
                c.reloptions AS options, \
                ARRAY(SELECT format('GRANT %s ON org.%I TO %s%s;', x.privilege_type, c.relname, \
                             CASE x.grantee WHEN 0 THEN 'PUBLIC' ELSE x.grantee::regrole::text END, \
                             CASE WHEN x.is_grantable THEN ' WITH GRANT OPTION' ELSE '' END) \
                        FROM aclexplode(c.relacl) x WHERE x.grantee <> c.relowner) AS grants, \
                ARRAY(SELECT DISTINCT a.attname::text FROM pg_attribute a \
                       WHERE a.attnum > 0 AND (a.attrelid = c.oid OR a.attrelid IN ( \
                             SELECT d.refobjid FROM pg_rewrite r \
                               JOIN pg_depend d ON d.classid = 'pg_rewrite'::regclass \
                                AND d.objid = r.oid AND d.refclassid = 'pg_class'::regclass \
                              WHERE r.ev_class = c.oid))) AS taken \
           FROM pg_class c \
          WHERE c.relnamespace = 'org'::regnamespace AND c.relname = $1 \
            AND c.relkind IN ('v', 'r', 'p') \
            AND blank.list_settings(obj_description(c.oid, 'pg_class')) IS NOT NULL",
    )
    .bind(list)
    .fetch_optional(conn)
    .await
    .context("read how a list is kept")?;
    let kept = |(relation, reads, comment, options, grants, taken): Row| Kept {
        relation,
        reads,
        comment,
        options,
        grants,
        taken,
    };
    Ok(row.map(kept))
}

/// What changes a list, and what takes that back.
struct Change {
    up: String,
    down: String,
}

impl Kept {
    /// Nothing when the list isn't made in a way that takes a column.
    fn change(mut self, list: &str, new: &[WhatsAppNewColumn]) -> Option<Change> {
        let view = (self.relation == "v").then(|| self.reads.take()).flatten();
        if view.is_none() && self.relation == "v" {
            return None;
        }
        let what = if view.is_some() { "VIEW" } else { "TABLE" };
        let mut settings: Value = serde_json::from_str(&self.comment).ok()?;
        let declared = settings["list"].as_object_mut()?;
        let table = declared["rows"]["table"].as_str()?.to_string();
        let edit = declared.entry("edit").or_insert_with(|| json!({}));
        let edit = edit.as_object_mut()?;
        let (mut adds, mut drops, mut shows) = (Vec::new(), Vec::new(), Vec::new());
        for column in new {
            // A table shows its columns under their own names.
            let name = match view {
                Some(_) => free_name(&column.name, &mut self.taken),
                None => column.name.clone(),
            };
            let quoted = quote_identifier(&name);
            adds.push(format!("ADD COLUMN {quoted} {}", kind_of(column.kind)));
            drops.push(format!("DROP COLUMN {quoted}"));
            shows.push(format!("{quoted} AS {}", quote_identifier(&column.name)));
            edit.insert(column.name.clone(), declared_as(name, column.kind));
        }
        let (list, table) = (quote_identifier(list), quote_identifier(&table));
        let (before, after) = (self.comment, settings.to_string());
        let (before, after) = (quote_literal(&before), quote_literal(&after));
        let mut up = format!("ALTER TABLE org.{table} {};\n", adds.join(", "));
        let mut down = String::new();
        if let Some(reads) = &view {
            let options = self.options.as_deref().unwrap_or_default();
            let with = match options.is_empty() {
                true => String::new(),
                false => format!(" WITH ({})", options.join(", ")),
            };
            let reads = reads.trim_end().trim_end_matches(';');
            up += &format!(
                "CREATE OR REPLACE VIEW org.{list}{with} AS\n{};\n",
                with_columns(reads, &shows)?
            );
            down += &format!(
                "DROP VIEW org.{list};\nCREATE VIEW org.{list}{with} AS\n{reads};\n{}\n",
                self.grants.join("\n")
            );
        }
        up += &format!("COMMENT ON {what} org.{list} IS {after};");
        down += &format!("COMMENT ON {what} org.{list} IS {before};\n");
        down += &format!("ALTER TABLE org.{table} {};", drops.join(", "));
        Some(Change { up, down })
    }
}

/// Puts columns after all others that a view reads. Postgres itself wrote the view down, so its
/// own `FROM` is the only one that stands this far to the left.
fn with_columns(reads: &str, new: &[String]) -> Option<String> {
    const FROM: &str = "\n   FROM ";
    let (columns, from) = reads.split_once(FROM)?;
    Some(format!(
        "{columns},\n    {}{FROM}{from}",
        new.join(",\n    ")
    ))
}

/// A name for the column in the table, made of the words of the question, that no column
/// has.
fn free_name(words: &str, taken: &mut Vec<String>) -> String {
    let mut name = String::new();
    for letter in words.to_lowercase().chars() {
        if name.len() + letter.len_utf8() > LONGEST {
            break;
        }
        if letter.is_alphanumeric() {
            name.push(letter);
        } else if !name.is_empty() && !name.ends_with('_') {
            name.push('_');
        }
    }
    let name = match name.trim_end_matches('_') {
        "" => "answer".to_string(),
        name => name.to_string(),
    };
    let mut free = name.clone();
    for number in 2.. {
        if !taken.contains(&free) {
            break;
        }
        free = format!("{name}_{number}");
    }
    taken.push(free.clone());
    free
}

fn kind_of(kind: FieldKind) -> &'static str {
    match kind {
        FieldKind::Number | FieldKind::Money | FieldKind::Percent => "numeric",
        FieldKind::Date => "date",
        FieldKind::Moment => "timestamptz",
        FieldKind::Flag => "boolean",
        _ => "text",
    }
}

/// The column in the settings of the list, so that somebody can also write into it by hand.
fn declared_as(column: String, kind: FieldKind) -> Value {
    let shown = match kind {
        FieldKind::LongText => "long_text",
        FieldKind::Email => "email",
        FieldKind::File => "file",
        _ => return column.into(),
    };
    json!({ "column": column, "as": shown })
}

impl Database {
    /// Gives a list new columns as the person, under this title in the history. Gives the
    /// number of the change, or nothing when Postgres doesn't let the list or the person do
    /// it.
    pub fn whatsapp_add_columns(
        &self,
        list: &str,
        new: Vec<WhatsAppNewColumn>,
        title: String,
    ) -> impl Future<Output = anyhow::Result<Option<i64>>> + Send + 'static {
        let (db, list) = (self.clone(), list.to_string());
        self.run(async move {
            let kept = read(&db, WhatsAppBy::Person, async |conn| {
                kept(conn, &list).await
            });
            let change = kept.await?.and_then(|kept| kept.change(&list, &new));
            let Some(Change { up, down }) = change else {
                return Ok(None);
            };
            let who = db.person().to_string();
            let proposed = db.propose_migration(who.clone(), title, up, down).await?;
            let MigrationProposal::Recorded(change) = proposed else {
                return Ok(None);
            };
            match db.apply_migration(change.id, who).await? {
                Outcome::Done => Ok(Some(change.id)),
                Outcome::Failed(_) => Ok(None),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_gets_the_columns_after_its_own() {
        let reads = " SELECT j.item AS \"Item\",\n    ( SELECT max(v.day) AS max\n           \
                     FROM org.visits v) AS \"Last\"\n   FROM org.jobs j\n  ORDER BY j.id";
        let whole = with_columns(reads, &["size AS \"Size\"".to_string()]).unwrap();
        assert!(whole.contains("AS \"Last\",\n    size AS \"Size\"\n   FROM org.jobs j\n"));
        assert_eq!(with_columns(" SELECT 1 AS one", &[]), None);
    }

    #[test]
    fn a_column_gets_a_name_that_is_free() {
        let mut taken = vec!["which_day".to_string()];
        assert_eq!(free_name("Which day?", &mut taken), "which_day_2");
        assert_eq!(free_name("Which day?", &mut taken), "which_day_3");
        assert_eq!(free_name("Größe", &mut taken), "größe");
        assert_eq!(free_name("?!", &mut taken), "answer");
    }
}
