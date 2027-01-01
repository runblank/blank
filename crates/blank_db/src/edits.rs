//! Reading what a list or sheet lets a person change by hand, and doing the changes.

use anyhow::Context;
use blank_core::{
    EditDecl, FieldKind, FieldSpec, Json, JsonMap, ListColumn, ListEdit, ListViews, Origin, RowRef,
    Sheet, SheetRef, parse_json,
};
use sqlx::PgConnection;
use sqlx::postgres::PgDatabaseError;
use std::collections::{BTreeSet, HashMap, HashSet};

use crate::Database;

/// What a person reads when Postgres says that they may not change something.
pub const NOT_ALLOWED: &str = "You are not allowed to change this. Nothing was saved.";

/// What a person reads when a change could not be kept for a reason that says them nothing.
pub const NOT_SAVED: &str = "This could not be saved, and nothing was changed.";

/// How a hand change or an undo of one went. It has no `Debug`, so a refusal's words are
/// never printed by accident.
#[derive(Clone, PartialEq, Eq)]
pub struct HandChanged {
    /// True when the workspace kept the change.
    pub done: bool,
    /// One plain sentence for the person when it was refused.
    pub refusal: Option<String>,
    /// The id to give `undo_change` when a change was kept.
    pub change: Option<i64>,
    /// A short fixed word for a log line that says how it stands.
    pub kind: &'static str,
}

impl HandChanged {
    /// A change that was kept, with its id.
    fn kept(change: i64) -> HandChanged {
        HandChanged {
            done: true,
            refusal: None,
            change: Some(change),
            kind: "done",
        }
    }

    /// A change that was taken back.
    fn undone() -> HandChanged {
        HandChanged {
            done: true,
            refusal: None,
            change: None,
            kind: "done",
        }
    }

    /// A refusal, with the plain sentence and the fixed word for a log line.
    fn refused(refusal: HandRefusal) -> HandChanged {
        HandChanged {
            done: false,
            refusal: Some(refusal.sentence),
            change: None,
            kind: refusal.kind,
        }
    }
}

/// Why a hand change or an undo was refused, and how it is told apart for a log line.
struct HandRefusal {
    sentence: String,
    kind: &'static str,
}

/// Reads a database refusal of a hand change or an undo into plain words for the person.
/// Keywords in the database's own error code tell the cases apart where they can; a
/// message raised by the workspace's own function or trigger is shown as it is.
fn refusal_from_database(
    database: &(dyn sqlx::error::DatabaseError + 'static),
    undo: bool,
) -> HandRefusal {
    let refusal = crate::dry_run::refusal(database);
    if refusal.kind == crate::dry_run::RefusalKind::Rule {
        let message = refusal
            .for_person
            .strip_prefix(crate::dry_run::RULE_REFUSAL_PREFIX)
            .unwrap_or(&refusal.for_person);
        return HandRefusal {
            sentence: message.to_string(),
            kind: "rule",
        };
    }
    let code = database
        .try_downcast_ref::<PgDatabaseError>()
        .map(PgDatabaseError::code)
        .unwrap_or("");
    let (sentence, kind) = if undo {
        match code {
            "BK101" => (
                "This was changed again since, so it cannot be taken back.",
                "out_of_date",
            ),
            _ => (
                "This could not be taken back, and nothing was changed.",
                "other",
            ),
        }
    } else {
        match code {
            "BK101" => (
                "This was changed since you opened it. Nothing was saved.",
                "out_of_date",
            ),
            "BK102" => (
                "Other things still point to this, so it cannot be deleted.",
                "referenced",
            ),
            "BK103" | "23503" => (
                "The thing it points to is no longer there. Nothing was saved.",
                "foreign_key",
            ),
            "BK104" | "42501" => (NOT_ALLOWED, "not_allowed"),
            "23502" => (
                "A value that is needed was left empty. Nothing was saved.",
                "missing",
            ),
            "23505" => (
                "Another row already has that value. Nothing was saved.",
                "unique",
            ),
            "23514" => (
                "That value is not allowed here. Nothing was saved.",
                "value",
            ),
            other if other.starts_with("22") => (
                "That value is not allowed here. Nothing was saved.",
                "value",
            ),
            _ => (NOT_SAVED, "other"),
        }
    };
    HandRefusal {
        sentence: sentence.to_string(),
        kind,
    }
}

/// The refusal for a change the origin does not declare.
fn cannot_by_hand() -> HandRefusal {
    HandRefusal {
        sentence: "That cannot be changed by hand.".to_string(),
        kind: "not_declared",
    }
}

/// Holds the values a change sets to the choices their column declares. An empty value is
/// left to the table's own rules for a needed value.
fn check_choices(columns: &[HandColumn], values: &JsonMap<String, Json>) -> Option<HandRefusal> {
    for (column, value) in values {
        let Some(declared) = columns
            .iter()
            .find(|declared| declared.table_column == *column)
        else {
            continue;
        };
        if declared.spec.kind != FieldKind::Choice || declared.spec.choices.is_empty() {
            continue;
        }
        let allowed = match value {
            Json::Null => true,
            Json::String(text) if text.is_empty() => true,
            Json::String(text) => declared.spec.choices.iter().any(|choice| choice == text),
            _ => false,
        };
        if !allowed {
            return Some(HandRefusal {
                sentence: "That value is not allowed here. Nothing was saved.".to_string(),
                kind: "value",
            });
        }
    }
    None
}

/// Holds a list of changes to what the origin declares: only its table, only columns its
/// edit declarations name, and only the kinds of change it allows.
fn check_changes(decl: &HandDecl, from: &Origin, changes: &[Json]) -> Option<HandRefusal> {
    let declared = |column: &str| {
        decl.columns
            .iter()
            .any(|declared| declared.table_column == column)
    };
    match from {
        Origin::Page { .. } => Some(cannot_by_hand()),
        Origin::Sheet { .. } => {
            if changes.len() != 1 {
                return Some(cannot_by_hand());
            }
            let Some(change) = changes[0].as_object() else {
                return Some(cannot_by_hand());
            };
            match change.get("op").and_then(Json::as_str) {
                Some("insert") => check_group_insert(decl, change),
                Some("update") => {
                    if change.get("table").and_then(Json::as_str) != Some(decl.table.as_str()) {
                        return Some(cannot_by_hand());
                    }
                    let Some(sheet_key) = decl.sheet_row_key.as_ref() else {
                        return Some(cannot_by_hand());
                    };
                    match change.get("key") {
                        Some(Json::Object(key)) if Json::Object(key.clone()) == *sheet_key => {}
                        _ => return Some(cannot_by_hand()),
                    }
                    let Some(Json::Object(set)) = change.get("set") else {
                        return Some(cannot_by_hand());
                    };
                    if set.keys().any(|column| !declared(column)) {
                        return Some(cannot_by_hand());
                    }
                    if let Some(refusal) = check_choices(&decl.columns, set) {
                        return Some(refusal);
                    }
                    None
                }
                _ => Some(cannot_by_hand()),
            }
        }
        Origin::List { .. } => {
            for change in changes {
                let Some(change) = change.as_object() else {
                    return Some(cannot_by_hand());
                };
                if change.get("table").and_then(Json::as_str) != Some(decl.table.as_str()) {
                    return Some(cannot_by_hand());
                }
                match change.get("op").and_then(Json::as_str) {
                    Some("insert") => {
                        if !decl.can_add {
                            return Some(cannot_by_hand());
                        }
                        let Some(Json::Object(row)) = change.get("row") else {
                            return Some(cannot_by_hand());
                        };
                        if row.keys().any(|column| !declared(column)) {
                            return Some(cannot_by_hand());
                        }
                        if let Some(refusal) = check_choices(&decl.columns, row) {
                            return Some(refusal);
                        }
                    }
                    Some("update") => {
                        if !matches!(change.get("key"), Some(Json::Object(_))) {
                            return Some(cannot_by_hand());
                        }
                        let Some(Json::Object(set)) = change.get("set") else {
                            return Some(cannot_by_hand());
                        };
                        if set.keys().any(|column| !declared(column)) {
                            return Some(cannot_by_hand());
                        }
                        if let Some(refusal) = check_choices(&decl.columns, set) {
                            return Some(refusal);
                        }
                    }
                    Some("delete") => {
                        if !decl.can_delete || !matches!(change.get("key"), Some(Json::Object(_))) {
                            return Some(cannot_by_hand());
                        }
                    }
                    _ => return Some(cannot_by_hand()),
                }
            }
            None
        }
    }
}

/// Holds an insert from a sheet to what one of its groups offers: a list whose table the
/// insert writes, columns the list edits or its group's `"set"` names, and each `"set"`
/// column there with exactly its value.
fn check_group_insert(decl: &HandDecl, change: &JsonMap<String, Json>) -> Option<HandRefusal> {
    let table = change.get("table").and_then(Json::as_str);
    let Some(Json::Object(row)) = change.get("row") else {
        return Some(cannot_by_hand());
    };
    for add in &decl.group_adds {
        if Some(add.table.as_str()) != table {
            continue;
        }
        let declared = row.keys().all(|column| {
            add.set.contains_key(column)
                || add
                    .columns
                    .iter()
                    .any(|declared| declared.table_column == *column)
        });
        if !declared {
            continue;
        }
        let set_matches = add
            .set
            .iter()
            .all(|(column, value)| row.get(column) == Some(value));
        if !set_matches {
            continue;
        }
        if let Some(refusal) = check_choices(&add.columns, row) {
            return Some(refusal);
        }
        return None;
    }
    Some(cannot_by_hand())
}

/// Removes a pending hand change record after its transaction was rolled back.
async fn clear_pending(db: &Database, id: i64) {
    let cleared = sqlx::query("DELETE FROM blank_core.hand_changes WHERE id = $1 AND NOT applied")
        .bind(id)
        .execute(db.core())
        .await
        .is_ok();
    if !cleared {
        tracing::warn!(id, "could not clear a pending hand change record");
    }
}

/// Clears the one-time undo key after a refused or failed undo.
async fn clear_token(db: &Database, id: i64, token: &str) {
    let cleared = sqlx::query(
        "UPDATE blank_core.hand_changes SET token = NULL \
         WHERE id = $1 AND token = $2::uuid",
    )
    .bind(id)
    .bind(token)
    .execute(db.core())
    .await
    .is_ok();
    if !cleared {
        tracing::warn!(id, "could not clear a hand change's undo key");
    }
}

impl Database {
    /// Applies a list of row changes a person makes by hand in one transaction as role
    /// org, records them with the list that undoes them, and gives back what happened.
    pub fn change(
        &self,
        from: Origin,
        changes: Vec<Json>,
    ) -> impl Future<Output = anyhow::Result<HandChanged>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let _guard = db.inner.org_writes.lock().await;
            if let Origin::Page { page } = &from {
                let allowed = crate::lists::read_only(&db, async |conn| {
                    crate::acts::page_change_allowed(&mut *conn, page, &changes).await
                })
                .await
                .context("read the page's board moves")?;
                if !allowed {
                    return Ok(HandChanged::refused(cannot_by_hand()));
                }
            } else {
                let declaration = match crate::lists::read_only(&db, async |conn| {
                    origin_declaration(&mut *conn, &from).await
                })
                .await
                {
                    Ok(declaration) => declaration,
                    Err(error) => {
                        // A function that raises or runs out of time when read again is a
                        // refusal in plain words, not a failure carrying database text.
                        let from_database = error.chain().any(|cause| {
                            matches!(
                                cause.downcast_ref::<sqlx::Error>(),
                                Some(sqlx::Error::Database(_))
                            )
                        });
                        if from_database {
                            return Ok(HandChanged::refused(HandRefusal {
                                sentence: "This could not be saved, and nothing was changed."
                                    .to_string(),
                                kind: "other",
                            }));
                        }
                        return Err(error).context("read what the origin lets a person change");
                    }
                };
                let Some(declaration) = declaration else {
                    return Ok(HandChanged::refused(cannot_by_hand()));
                };
                if let Some(refusal) = check_changes(&declaration, &from, &changes) {
                    return Ok(HandChanged::refused(refusal));
                }
            }
            apply_hand_changes_locked(&db, changes).await
        })
    }

    /// Reads the stored values of one row, for the columns the origin declares for its
    /// table. `None` when there is no such row or the origin declares nothing by hand.
    pub fn row(
        &self,
        from: Origin,
        row: RowRef,
    ) -> impl Future<Output = anyhow::Result<Option<Json>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            crate::lists::read_only(&db, async |conn| row_values(&mut *conn, &from, &row).await)
                .await
                .context("read the row's values")
        })
    }

    /// Whether this person may change `column` of the row named by `table` and `key`: the
    /// update is tried with the person's own rights and taken back at once. False when
    /// there is no such row or no right.
    pub fn can_change_column(
        &self,
        table: &str,
        key: Json,
        column: &str,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let db = self.clone();
        let table = table.to_string();
        let column = column.to_string();
        self.run(async move {
            let mut conn = db.org().acquire().await.context("take an org connection")?;
            let outcome: anyhow::Result<bool> = async {
                let key_columns = table_key_columns(&mut conn, &table).await?;
                let key_object = match &key {
                    Json::Object(key) => key,
                    _ => return Ok(false),
                };
                if key_columns.is_empty()
                    || key_object.len() != key_columns.len()
                    || key_columns
                        .iter()
                        .any(|column| !key_object.contains_key(column))
                    || key_object
                        .values()
                        .any(|value| matches!(value, Json::Null | Json::Array(_) | Json::Object(_)))
                {
                    return Ok(false);
                }
                let table_quote = quote_ident(&table);
                let column_quote = quote_ident(&column);
                let key_tuple = key_columns
                    .iter()
                    .map(|column| format!("t.{}", quote_ident(column)))
                    .collect::<Vec<_>>()
                    .join(", ");
                let key_select = key_columns
                    .iter()
                    .map(|column| quote_ident(column))
                    .collect::<Vec<_>>()
                    .join(", ");
                let sql = format!(
                    "UPDATE org.{table_quote} AS t SET {column_quote} = t.{column_quote} \
                      WHERE ({key_tuple}) = (SELECT {key_select} \
                         FROM jsonb_populate_record(NULL::org.{table_quote}, $1::jsonb))"
                );
                let mut tx = sqlx::Connection::begin(&mut *conn)
                    .await
                    .context("begin the update check")?;
                sqlx::query("SET LOCAL statement_timeout = '10s'")
                    .execute(&mut *tx)
                    .await
                    .context("set the update check's timeout")?;
                let updated: Result<u64, sqlx::Error> = sqlx::query(sqlx::AssertSqlSafe(sql))
                    .bind(key.to_string())
                    .execute(&mut *tx)
                    .await
                    .map(|done| done.rows_affected());
                let result = match updated {
                    Ok(count) => Ok(count > 0),
                    Err(sqlx::Error::Database(_)) => Ok(false),
                    Err(error) => Err(error).context("check whether the column may be changed"),
                };
                tx.rollback().await.context("take the update check back")?;
                result
            }
            .await;
            crate::close_quietly(conn).await;
            outcome
        })
    }

    /// Offers the rows a link column a person edits can point at, by label, filtered by
    /// `search` without regard to capitals. At most `limit` rows and never more than 50.
    pub fn options(
        &self,
        from: Origin,
        table: String,
        column: String,
        search: Option<String>,
        limit: u32,
    ) -> impl Future<Output = anyhow::Result<LinkOptions>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            crate::lists::read_only(&db, async |conn| {
                options_of(&mut *conn, &from, &table, &column, search.as_deref(), limit).await
            })
            .await
            .context("read the rows a link can point at")
        })
    }

    /// Takes a hand change back by applying the list it was kept with, once. Refuses when
    /// the change was already taken back, for an id that does not exist, or when a row was
    /// changed again since.
    pub fn undo_change(
        &self,
        change: i64,
    ) -> impl Future<Output = anyhow::Result<HandChanged>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let _guard = db.inner.org_writes.lock().await;
            let issued: Option<(String, String)> = sqlx::query_as(
                "UPDATE blank_core.hand_changes SET token = gen_random_uuid() \
                  WHERE id = $1 AND applied AND undone_at IS NULL \
                  RETURNING token::text, undo::text",
            )
            .bind(change)
            .fetch_optional(db.core())
            .await
            .context("issue the undo key")?;
            let Some((token, undo)) = issued else {
                return Ok(HandChanged::refused(HandRefusal {
                    sentence: "There is nothing to take back.".to_string(),
                    kind: "nothing",
                }));
            };
            let mut conn = match db.org().acquire().await {
                Ok(conn) => conn,
                Err(error) => {
                    clear_token(&db, change, &token).await;
                    return Err(error).context("take an org connection");
                }
            };
            let outcome: anyhow::Result<Result<(), HandRefusal>> = async {
                let mut tx = sqlx::Connection::begin(&mut *conn)
                    .await
                    .context("begin the undo transaction")?;
                sqlx::query("SET LOCAL statement_timeout = '30s'")
                    .execute(&mut *tx)
                    .await
                    .context("set the undo statement timeout")?;
                let tried: Result<(), sqlx::Error> =
                    sqlx::query("SELECT blank.apply_hand_changes($1::jsonb)")
                        .bind(&undo)
                        .execute(&mut *tx)
                        .await
                        .map(|_| ());
                match tried {
                    Ok(()) => {
                        let kept = sqlx::query("SELECT blank.hand_change_undone($1, $2::uuid)")
                            .bind(change)
                            .bind(&token)
                            .execute(&mut *tx)
                            .await;
                        match kept {
                            Ok(_) => match tx.commit().await {
                                Ok(()) => Ok(Ok(())),
                                Err(sqlx::Error::Database(database)) => {
                                    Ok(Err(refusal_from_database(database.as_ref(), true)))
                                }
                                Err(error) => Err(error).context("commit the undo transaction"),
                            },
                            Err(sqlx::Error::Database(database)) => {
                                tx.rollback().await.context("roll back the refused undo")?;
                                Ok(Err(refusal_from_database(database.as_ref(), true)))
                            }
                            Err(error) => {
                                let _ = tx.rollback().await;
                                Err(error).context("record the undone hand change")
                            }
                        }
                    }
                    Err(sqlx::Error::Database(database)) => {
                        tx.rollback().await.context("roll back the refused undo")?;
                        Ok(Err(refusal_from_database(database.as_ref(), true)))
                    }
                    Err(error) => {
                        let _ = tx.rollback().await;
                        Err(error).context("take the hand change back")
                    }
                }
            }
            .await;
            crate::close_quietly(conn).await;
            match outcome {
                Ok(Ok(())) => Ok(HandChanged::undone()),
                Ok(Err(refusal)) => {
                    clear_token(&db, change, &token).await;
                    Ok(HandChanged::refused(refusal))
                }
                Err(error) => {
                    clear_token(&db, change, &token).await;
                    Err(error)
                }
            }
        })
    }
}

/// Applies a list of changes as one hand change while the caller holds the org write
/// lock. The rows and their record are kept or dropped together, and a refusal gives its
/// plain sentence.
pub(crate) async fn apply_hand_changes_locked(
    db: &Database,
    changes: Vec<Json>,
) -> anyhow::Result<HandChanged> {
    apply_hand_changes_with(db, changes, async |_, _| Ok(())).await
}

/// Like [`apply_hand_changes_locked`], and `after` writes something more that is kept or
/// dropped together with the rows. It gets the list that undoes them, the last change first.
pub(crate) async fn apply_hand_changes_with(
    db: &Database,
    changes: Vec<Json>,
    after: impl AsyncFnOnce(&mut PgConnection, &Json) -> anyhow::Result<()>,
) -> anyhow::Result<HandChanged> {
    let count = i32::try_from(changes.len()).unwrap_or(i32::MAX);
    let changes_json = Json::Array(changes).to_string();
    let (id, token): (i64, String) = sqlx::query_as(
        "INSERT INTO blank_core.hand_changes (token) \
         VALUES (gen_random_uuid()) RETURNING id, token::text",
    )
    .fetch_one(db.core())
    .await
    .context("issue the hand change's record")?;

    let mut conn = match db.org().acquire().await {
        Ok(conn) => conn,
        Err(error) => {
            clear_pending(db, id).await;
            return Err(error).context("take an org connection");
        }
    };
    let outcome: anyhow::Result<Result<(), HandRefusal>> = async {
        let mut tx = sqlx::Connection::begin(&mut *conn)
            .await
            .context("begin the hand change transaction")?;
        sqlx::query("SET LOCAL statement_timeout = '30s'")
            .execute(&mut *tx)
            .await
            .context("set the hand change statement timeout")?;
        let tried: Result<String, sqlx::Error> =
            sqlx::query_scalar("SELECT blank.apply_hand_changes($1::jsonb)::text")
                .bind(&changes_json)
                .fetch_one(&mut *tx)
                .await;
        match tried {
            Ok(undo) => {
                let made = serde_json::from_str(&undo).context("read what undoes the change")?;
                after(&mut tx, &made).await?;
                let kept =
                    sqlx::query("SELECT blank.hand_change_kept($1, $2::uuid, $3::jsonb, $4)")
                        .bind(id)
                        .bind(&token)
                        .bind(&undo)
                        .bind(count)
                        .execute(&mut *tx)
                        .await;
                match kept {
                    Ok(_) => match tx.commit().await {
                        Ok(()) => Ok(Ok(())),
                        Err(sqlx::Error::Database(database)) => {
                            Ok(Err(refusal_from_database(database.as_ref(), false)))
                        }
                        Err(error) => Err(error).context("commit the hand change transaction"),
                    },
                    Err(sqlx::Error::Database(database)) => {
                        tx.rollback()
                            .await
                            .context("roll back the refused hand change")?;
                        Ok(Err(refusal_from_database(database.as_ref(), false)))
                    }
                    Err(error) => {
                        let _ = tx.rollback().await;
                        Err(error).context("record the hand change")
                    }
                }
            }
            Err(sqlx::Error::Database(database)) => {
                tx.rollback()
                    .await
                    .context("roll back the refused hand change")?;
                Ok(Err(refusal_from_database(database.as_ref(), false)))
            }
            Err(error) => {
                let _ = tx.rollback().await;
                Err(error).context("apply the hand changes")
            }
        }
    }
    .await;
    crate::close_quietly(conn).await;
    match outcome {
        Ok(Ok(())) => Ok(HandChanged::kept(id)),
        Ok(Err(refusal)) => {
            clear_pending(db, id).await;
            Ok(HandChanged::refused(refusal))
        }
        Err(error) => {
            clear_pending(db, id).await;
            Err(error)
        }
    }
}

/// One row a link column can point at.
pub struct LinkChoice {
    /// The value of the column the link points at.
    pub key: Json,
    /// What a person reads for it.
    pub label: String,
}

/// The rows a link column offers, and whether there were more than were asked for.
pub struct LinkOptions {
    pub options: Vec<LinkChoice>,
    pub more: bool,
}

/// One column a list or sheet declares a person may edit.
#[derive(Clone, Debug)]
pub(crate) struct HandColumn {
    /// The column of the table the edit writes.
    pub table_column: String,
    /// What the window needs to edit it.
    pub spec: FieldSpec,
    /// The view column that edits it, for a list.
    pub view_column: Option<String>,
    /// The column of the other table that names a link's row, when declared.
    pub label: Option<String>,
}

/// One group's `"add"` declaration of a sheet, checked against the list it names.
#[derive(Clone, Debug)]
pub(crate) struct GroupAddDecl {
    /// The table of the list's rows.
    pub table: String,
    /// The columns the list declares in its `"edit"`.
    pub columns: Vec<HandColumn>,
    /// The columns every row added here gets by itself, with their values.
    pub set: JsonMap<String, Json>,
}

/// What a list or sheet lets a person change by hand, already checked against the
/// workspace's tables.
#[derive(Clone, Debug)]
pub(crate) struct HandDecl {
    pub table: String,
    pub columns: Vec<HandColumn>,
    pub can_add: bool,
    pub can_delete: bool,
    /// For a sheet, the one row its "row" declaration names.
    pub sheet_row_key: Option<Json>,
    /// For a sheet, the groups that let a person add a row by hand.
    pub group_adds: Vec<GroupAddDecl>,
}

/// Where a person was in the window, read again from the list's comment or the sheet's
/// own function for that key. `None` when it declares nothing valid by hand.
pub(crate) async fn origin_declaration(
    conn: &mut PgConnection,
    origin: &Origin,
) -> anyhow::Result<Option<HandDecl>> {
    match origin {
        Origin::List { list } => list_declaration(conn, list).await,
        Origin::Sheet { at } => sheet_declaration(conn, at).await,
        Origin::Page { .. } => Ok(None),
    }
}

/// Reads a sheet's "row" and field "edit" declarations from the function for its key,
/// checking them against the table named by "row".
pub(crate) async fn sheet_declaration(
    conn: &mut PgConnection,
    at: &SheetRef,
) -> anyhow::Result<Option<HandDecl>> {
    let has: bool = sqlx::query_scalar("SELECT blank.has_sheet($1)")
        .bind(&at.kind)
        .fetch_one(&mut *conn)
        .await
        .context("check for the sheet")?;
    if !has {
        return Ok(None);
    }
    let built: Option<String> = sqlx::query_scalar("SELECT blank.sheet($1, $2)::text")
        .bind(&at.kind)
        .bind(&at.key)
        .fetch_one(&mut *conn)
        .await
        .context("read the sheet's declaration")?;
    let Some(built) = built else {
        return Ok(None);
    };
    let Some(Json::Object(built)) = parse_json(&built) else {
        return Ok(None);
    };
    let raw_row = built.get("row").and_then(|value| {
        let object = value.as_object()?;
        let table = match object.get("table") {
            Some(Json::String(table)) if !table.is_empty() => table.clone(),
            _ => return None,
        };
        let key = match object.get("key") {
            Some(Json::Object(key)) => Json::Object(key.clone()),
            _ => return None,
        };
        Some(RowRef { table, key })
    });
    let row = match raw_row {
        Some(raw) => check_row_ref(conn, raw).await?,
        None => None,
    };
    let mut columns = Vec::new();
    if let Some(row) = &row
        && let Some(Json::Array(items)) = built.get("fields")
    {
        for item in items {
            let Some(item) = item.as_object() else {
                continue;
            };
            if json_text(item.get("label")).is_none() {
                continue;
            }
            let Some(decl) = EditDecl::read(item.get("edit")) else {
                continue;
            };
            let Some(spec) = column_spec(conn, &row.table, &decl).await? else {
                continue;
            };
            columns.push(HandColumn {
                table_column: decl.column,
                spec,
                view_column: None,
                label: decl.label,
            });
        }
    }
    let mut group_adds = Vec::new();
    if let Some(Json::Array(groups)) = built.get("groups") {
        for group in groups {
            let Some(group) = group.as_object() else {
                continue;
            };
            let Some(Json::Object(add)) = group.get("add") else {
                continue;
            };
            let list = match add.get("list") {
                Some(Json::String(list)) if !list.is_empty() => list,
                _ => continue,
            };
            let set = match add.get("set") {
                None => JsonMap::new(),
                Some(Json::Object(set)) => set.clone(),
                Some(_) => continue,
            };
            let Some(list_decl) = list_declaration(conn, list).await? else {
                continue;
            };
            if !list_decl.can_add {
                continue;
            }
            group_adds.push(GroupAddDecl {
                table: list_decl.table,
                columns: list_decl.columns,
                set,
            });
        }
    }
    if row.is_none() && group_adds.is_empty() {
        return Ok(None);
    }
    Ok(Some(HandDecl {
        table: row
            .as_ref()
            .map(|row| row.table.clone())
            .unwrap_or_default(),
        columns,
        can_add: false,
        can_delete: false,
        sheet_row_key: row.map(|row| row.key),
        group_adds,
    }))
}

/// Reads a list's "rows", "edit", "add" and "delete" declarations, checking them against
/// the tables, the list's shown columns and the columns its views name. `None` when the
/// declaration is missing or wrong, or when it names nothing a person may change.
pub(crate) async fn list_declaration(
    conn: &mut PgConnection,
    list_id: &str,
) -> anyhow::Result<Option<HandDecl>> {
    let settings: Option<String> = sqlx::query_scalar(
        "SELECT blank.list_settings(obj_description(c.oid, 'pg_class'))::text \
           FROM pg_class c \
          WHERE c.relnamespace = 'org'::regnamespace AND c.relname = $1 \
            AND c.relkind IN ('r', 'p', 'v', 'm') \
          LIMIT 1",
    )
    .bind(list_id)
    .fetch_optional(&mut *conn)
    .await
    .context("read the list's settings")?
    .flatten();
    let Some(settings) = settings else {
        return Ok(None);
    };
    let settings = match parse_json(&settings) {
        Some(Json::Object(settings)) => settings,
        _ => return Ok(None),
    };
    let settings = Json::Object(settings);

    let map: Option<String> = sqlx::query_scalar("SELECT blank.list_row_key_map($1)::text")
        .bind(list_id)
        .fetch_one(&mut *conn)
        .await
        .context("read the list's row key declaration")?;
    let Some(map) = map else {
        return Ok(None);
    };
    if !matches!(parse_json(&map), Some(Json::Object(_))) {
        return Ok(None);
    }
    let table = settings
        .get("rows")
        .and_then(|rows| rows.get("table"))
        .and_then(Json::as_str)
        .map(str::to_string);
    let Some(table) = table else {
        return Ok(None);
    };

    let shown: Vec<String> = sqlx::query_scalar("SELECT name FROM blank.list_columns($1)")
        .bind(list_id)
        .fetch_all(&mut *conn)
        .await
        .context("read the list's shown columns")?;

    let views = crate::lists::list_views_with(&mut *conn, list_id, Some(&settings)).await?;
    let in_view = |column: &str| {
        views.board.as_ref().is_some_and(|view| view.by == column)
            || views
                .calendar
                .as_ref()
                .is_some_and(|view| view.day == column || view.end.as_deref() == Some(column))
            || views.timeline.as_ref().is_some_and(|view| {
                view.start == column
                    || view.end.as_deref() == Some(column)
                    || view.after.as_deref() == Some(column)
            })
    };
    let mut columns = Vec::new();
    if let Some(Json::Object(edit)) = settings.get("edit") {
        for (view_name, value) in edit {
            if !shown.iter().any(|shown| shown == view_name) && !in_view(view_name) {
                continue;
            }
            let Some(decl) = EditDecl::read(Some(value)) else {
                continue;
            };
            let Some(spec) = column_spec(conn, &table, &decl).await? else {
                continue;
            };
            columns.push(HandColumn {
                table_column: decl.column,
                spec,
                view_column: Some(view_name.clone()),
                label: decl.label,
            });
        }
    }
    let can_add = !matches!(settings.get("add"), Some(Json::Bool(false)));
    let can_delete = !matches!(settings.get("delete"), Some(Json::Bool(false)));
    Ok(Some(HandDecl {
        table,
        columns,
        can_add,
        can_delete,
        sheet_row_key: None,
        group_adds: Vec::new(),
    }))
}

/// Builds what a list's window is told about changing rows by hand, from the settings,
/// shown columns and views already read for the list. `None` when the list declares
/// nothing valid by hand.
pub(crate) async fn list_edit_with(
    conn: &mut PgConnection,
    list_id: &str,
    settings: Option<&Json>,
    shown: &[String],
    views: &ListViews,
    columns: &[ListColumn],
) -> anyhow::Result<Option<ListEdit>> {
    let Some(settings) = settings else {
        return Ok(None);
    };
    let map: Option<String> = sqlx::query_scalar("SELECT blank.list_row_key_map($1)::text")
        .bind(list_id)
        .fetch_one(&mut *conn)
        .await
        .context("read the list's row key declaration")?;
    let Some(map) = map else {
        return Ok(None);
    };
    if !matches!(parse_json(&map), Some(Json::Object(_))) {
        return Ok(None);
    }
    let table = settings
        .get("rows")
        .and_then(|rows| rows.get("table"))
        .and_then(Json::as_str)
        .map(str::to_string);
    let Some(table) = table else {
        return Ok(None);
    };
    let in_view = |column: &str| {
        views.board.as_ref().is_some_and(|view| view.by == column)
            || views
                .calendar
                .as_ref()
                .is_some_and(|view| view.day == column || view.end.as_deref() == Some(column))
            || views.timeline.as_ref().is_some_and(|view| {
                view.start == column
                    || view.end.as_deref() == Some(column)
                    || view.after.as_deref() == Some(column)
            })
    };
    let mut declared: Vec<HandColumn> = Vec::new();
    let mut candidates: Vec<(String, EditDecl)> = Vec::new();
    if let Some(Json::Object(edit)) = settings.get("edit") {
        for (view_name, value) in edit {
            if !shown.iter().any(|shown| shown == view_name) && !in_view(view_name) {
                continue;
            }
            if let Some(decl) = EditDecl::read(Some(value)) {
                candidates.push((view_name.clone(), decl));
            }
        }
    }
    let decls: Vec<&EditDecl> = candidates.iter().map(|(_, decl)| decl).collect();
    let specs = column_specs(conn, &table, &decls).await?;
    for ((view_name, decl), spec) in candidates.into_iter().zip(specs) {
        if let Some(spec) = spec {
            declared.push(HandColumn {
                table_column: decl.column,
                spec,
                view_column: Some(view_name),
                label: decl.label,
            });
        }
    }
    let fields = columns
        .iter()
        .map(|column| {
            declared
                .iter()
                .find(|declared| declared.view_column.as_deref() == Some(column.name.as_str()))
                .map(|declared| declared.spec.clone())
        })
        .collect();
    let can_add = !matches!(settings.get("add"), Some(Json::Bool(false)));
    let can_delete = !matches!(settings.get("delete"), Some(Json::Bool(false)));
    Ok(Some(ListEdit {
        table,
        fields,
        can_add,
        can_delete,
    }))
}

type ColumnSpecRow = (String, bool, String, String, bool, String, String, i64);
async fn column_specs(
    conn: &mut PgConnection,
    table: &str,
    decls: &[&EditDecl],
) -> anyhow::Result<Vec<Option<FieldSpec>>> {
    if decls.is_empty() {
        return Ok(Vec::new());
    }
    let names: Vec<String> = decls.iter().map(|decl| decl.column.clone()).collect();
    let rows: Vec<ColumnSpecRow> = sqlx::query_as(
        "SELECT a.attname::text, a.attnotnull, a.attidentity::text, a.attgenerated::text, \
                (d.adbin IS NOT NULL), t.typname::text, t.typtype::text, t.oid::bigint \
           FROM pg_attribute a \
           JOIN pg_class c ON c.oid = a.attrelid \
           JOIN pg_type t ON t.oid = a.atttypid \
           LEFT JOIN pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum \
          WHERE c.relnamespace = 'org'::regnamespace AND c.relname = $1 \
            AND c.relkind IN ('r', 'p') AND a.attname = ANY($2) \
            AND a.attnum > 0 AND NOT a.attisdropped",
    )
    .bind(table)
    .bind(&names)
    .fetch_all(&mut *conn)
    .await
    .context("read the table columns")?;
    let linked: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT a1.attname::text \
           FROM pg_constraint con \
           JOIN pg_class c1 ON c1.oid = con.conrelid \
           JOIN pg_attribute a1 ON a1.attrelid = con.conrelid AND a1.attnum = ANY (con.conkey) \
           JOIN pg_class c2 ON c2.oid = con.confrelid \
           JOIN pg_attribute a2 ON a2.attrelid = con.confrelid AND a2.attnum = ANY (con.confkey) \
          WHERE con.contype = 'f' \
            AND c1.relnamespace = 'org'::regnamespace AND c1.relname = $1 \
            AND c1.relkind IN ('r', 'p') AND a1.attname = ANY($2) \
            AND array_length(con.conkey, 1) = 1 AND array_length(con.confkey, 1) = 1 \
            AND c2.relnamespace = 'org'::regnamespace AND c2.relkind IN ('r', 'p')",
    )
    .bind(table)
    .bind(&names)
    .fetch_all(&mut *conn)
    .await
    .context("read the columns' foreign keys")?;
    let linked: HashSet<String> = linked.into_iter().collect();
    let enum_oids: Vec<i64> = rows
        .iter()
        .filter(|row| row.6 == "e")
        .map(|row| row.7)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut enums: HashMap<i64, Vec<String>> = HashMap::new();
    if !enum_oids.is_empty() {
        let labels: Vec<(i64, String)> = sqlx::query_as(
            "SELECT enumtypid::bigint, enumlabel::text FROM pg_enum \
              WHERE enumtypid = ANY($1::bigint[]) ORDER BY enumtypid, enumsortorder",
        )
        .bind(&enum_oids)
        .fetch_all(&mut *conn)
        .await
        .context("read the enum's values")?;
        for (oid, label) in labels {
            enums.entry(oid).or_default().push(label);
        }
    }
    let attrs: HashMap<String, ColumnSpecRow> =
        rows.into_iter().map(|row| (row.0.clone(), row)).collect();
    let mut out = Vec::with_capacity(decls.len());
    for decl in decls {
        let Some(row) = attrs.get(&decl.column) else {
            out.push(None);
            continue;
        };
        let (_, not_null, identity, generated, has_default, type_name, type_kind, type_oid) = row;
        if !generated.is_empty() || identity == "a" {
            out.push(None);
            continue;
        }
        let required = *not_null && identity.is_empty() && !*has_default;
        let (kind, choices) = if linked.contains(&decl.column) {
            (FieldKind::Link, Vec::new())
        } else {
            match type_name.as_str() {
                "text" | "varchar" => {
                    if let Some(choices) = &decl.choices {
                        (FieldKind::Choice, choices.clone())
                    } else {
                        let kind = match decl.as_kind.as_deref() {
                            Some("long_text") => FieldKind::LongText,
                            Some("email") => FieldKind::Email,
                            Some("phone") => FieldKind::Phone,
                            Some("web") => FieldKind::Web,
                            Some("file") => FieldKind::File,
                            _ => FieldKind::Text,
                        };
                        (kind, Vec::new())
                    }
                }
                "int2" | "int4" | "int8" | "numeric" | "float4" | "float8" => {
                    let kind = match decl.as_kind.as_deref() {
                        Some("money") => FieldKind::Money,
                        Some("percent") => FieldKind::Percent,
                        _ => FieldKind::Number,
                    };
                    (kind, Vec::new())
                }
                "date" => (FieldKind::Date, Vec::new()),
                "timestamp" | "timestamptz" => (FieldKind::Moment, Vec::new()),
                "bool" => (FieldKind::Flag, Vec::new()),
                "uuid" => (FieldKind::Text, Vec::new()),
                _ if type_kind == "e" => (
                    FieldKind::Choice,
                    enums.get(type_oid).cloned().unwrap_or_default(),
                ),
                _ => {
                    out.push(None);
                    continue;
                }
            }
        };
        out.push(Some(FieldSpec {
            column: decl.column.clone(),
            kind,
            required,
            choices,
        }));
    }
    Ok(out)
}
/// Works out the field a declared table column is edited as, from the table itself and
/// the hints in the declaration. `None` when the table or column is not there.
async fn column_spec(
    conn: &mut PgConnection,
    table: &str,
    decl: &EditDecl,
) -> anyhow::Result<Option<FieldSpec>> {
    let found: Option<(bool, String, String, bool, String, String, i64)> = sqlx::query_as(
        "SELECT a.attnotnull, a.attidentity::text, a.attgenerated::text, \
                (d.adbin IS NOT NULL), t.typname::text, t.typtype::text, t.oid::bigint \
           FROM pg_attribute a \
           JOIN pg_class c ON c.oid = a.attrelid \
           JOIN pg_type t ON t.oid = a.atttypid \
           LEFT JOIN pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum \
          WHERE c.relnamespace = 'org'::regnamespace AND c.relname = $1 \
            AND c.relkind IN ('r', 'p') AND a.attname = $2 \
            AND a.attnum > 0 AND NOT a.attisdropped \
          LIMIT 1",
    )
    .bind(table)
    .bind(&decl.column)
    .fetch_optional(&mut *conn)
    .await
    .context("read the table column")?;
    let Some((not_null, identity, generated, has_default, type_name, type_kind, type_oid)) = found
    else {
        return Ok(None);
    };
    // A column Postgres fills itself cannot be changed by hand.
    if !generated.is_empty() || identity == "a" {
        return Ok(None);
    }
    let required = not_null && identity.is_empty() && !has_default;

    let linked: Option<(String, String)> = sqlx::query_as(
        "SELECT c2.relname::text, a2.attname::text \
           FROM pg_constraint con \
           JOIN pg_class c1 ON c1.oid = con.conrelid \
           JOIN pg_attribute a1 ON a1.attrelid = con.conrelid AND a1.attnum = ANY (con.conkey) \
           JOIN pg_class c2 ON c2.oid = con.confrelid \
           JOIN pg_attribute a2 ON a2.attrelid = con.confrelid AND a2.attnum = ANY (con.confkey) \
          WHERE con.contype = 'f' \
            AND c1.relnamespace = 'org'::regnamespace AND c1.relname = $1 \
            AND c1.relkind IN ('r', 'p') AND a1.attname = $2 \
            AND array_length(con.conkey, 1) = 1 AND array_length(con.confkey, 1) = 1 \
            AND c2.relnamespace = 'org'::regnamespace AND c2.relkind IN ('r', 'p') \
          ORDER BY con.conname LIMIT 1",
    )
    .bind(table)
    .bind(&decl.column)
    .fetch_optional(&mut *conn)
    .await
    .context("read the column's foreign key")?;

    let (kind, choices) = if linked.is_some() {
        (FieldKind::Link, Vec::new())
    } else {
        match type_name.as_str() {
            "text" | "varchar" => {
                if let Some(choices) = &decl.choices {
                    (FieldKind::Choice, choices.clone())
                } else {
                    let kind = match decl.as_kind.as_deref() {
                        Some("long_text") => FieldKind::LongText,
                        Some("email") => FieldKind::Email,
                        Some("phone") => FieldKind::Phone,
                        Some("web") => FieldKind::Web,
                        Some("file") => FieldKind::File,
                        _ => FieldKind::Text,
                    };
                    (kind, Vec::new())
                }
            }
            "int2" | "int4" | "int8" | "numeric" | "float4" | "float8" => {
                let kind = match decl.as_kind.as_deref() {
                    Some("money") => FieldKind::Money,
                    Some("percent") => FieldKind::Percent,
                    _ => FieldKind::Number,
                };
                (kind, Vec::new())
            }
            "date" => (FieldKind::Date, Vec::new()),
            "timestamp" | "timestamptz" => (FieldKind::Moment, Vec::new()),
            "bool" => (FieldKind::Flag, Vec::new()),
            "uuid" => (FieldKind::Text, Vec::new()),
            _ if type_kind == "e" => {
                let labels: Vec<String> = sqlx::query_scalar(
                    "SELECT enumlabel::text FROM pg_enum \
                      WHERE enumtypid = $1::bigint::oid ORDER BY enumsortorder",
                )
                .bind(type_oid)
                .fetch_all(&mut *conn)
                .await
                .context("read the enum's values")?;
                (FieldKind::Choice, labels)
            }
            // A type with no kind a person edits by hand.
            _ => return Ok(None),
        }
    };
    Ok(Some(FieldSpec {
        column: decl.column.clone(),
        kind,
        required,
        choices,
    }))
}

/// Reads a sheet's "row" and field "edit" declarations against the tables, replacing the
/// first guesses `Sheet::from_json` made with each column's real field. A wrong
/// declaration leaves the field and the row uneditable, and the sheet still opens.
pub(crate) async fn resolve_sheet(
    conn: &mut PgConnection,
    built: &str,
    sheet: &mut Sheet,
) -> anyhow::Result<()> {
    let built = match parse_json(built) {
        Some(Json::Object(built)) => built,
        _ => {
            sheet.row = None;
            for field in &mut sheet.fields {
                field.edit = None;
            }
            return Ok(());
        }
    };
    let row = match sheet.row.take() {
        Some(candidate) => check_row_ref(conn, candidate).await?,
        None => None,
    };
    let table = row.as_ref().map(|row| row.table.clone());
    let mut edits: Vec<Option<EditDecl>> = Vec::new();
    if let Some(Json::Array(items)) = built.get("fields") {
        for item in items {
            let Some(item) = item.as_object() else {
                continue;
            };
            let Some(_label) = json_text(item.get("label")) else {
                continue;
            };
            let declared = EditDecl::read(item.get("edit"));
            let has_value = json_text(item.get("value")).is_some();
            if has_value || declared.is_some() {
                edits.push(declared);
            }
        }
    }
    for (index, field) in sheet.fields.iter_mut().enumerate() {
        field.edit = match (
            table.as_deref(),
            edits
                .get(index)
                .and_then(|declaration| declaration.as_ref()),
        ) {
            (Some(table), Some(declaration)) => column_spec(conn, table, declaration).await?,
            _ => None,
        };
    }
    sheet.row = row;
    Ok(())
}

/// Checks a sheet's row declaration against the table and its primary key.
async fn check_row_ref(conn: &mut PgConnection, raw: RowRef) -> anyhow::Result<Option<RowRef>> {
    let key_columns = table_key_columns(conn, &raw.table).await?;
    if key_columns.is_empty() {
        return Ok(None);
    }
    let key = match &raw.key {
        Json::Object(key) => key,
        _ => return Ok(None),
    };
    if key.len() != key_columns.len()
        || key_columns.iter().any(|column| !key.contains_key(column))
        || key
            .values()
            .any(|value| matches!(value, Json::Null | Json::Array(_) | Json::Object(_)))
    {
        return Ok(None);
    }
    Ok(Some(raw))
}

/// Every column of a table's primary key, in key order. Empty when the table is not
/// there or has no primary key.
pub(crate) async fn table_key_columns(
    conn: &mut PgConnection,
    table: &str,
) -> anyhow::Result<Vec<String>> {
    sqlx::query_scalar(
        "SELECT a.attname::text \
           FROM pg_class c \
           JOIN pg_index i ON i.indrelid = c.oid AND i.indisprimary \
           CROSS JOIN LATERAL unnest(i.indkey::smallint[]) WITH ORDINALITY AS k(attnum, ord) \
           JOIN pg_attribute a ON a.attrelid = i.indrelid AND a.attnum = k.attnum \
          WHERE c.relnamespace = 'org'::regnamespace AND c.relname = $1 \
            AND c.relkind IN ('r', 'p') \
          ORDER BY k.ord",
    )
    .bind(table)
    .fetch_all(&mut *conn)
    .await
    .context("read the table's key columns")
}

/// Text of a JSON value that holds words: a non-empty string or a number. `None` for
/// anything else.
fn json_text(value: Option<&Json>) -> Option<String> {
    match value {
        Some(Json::String(text)) if !text.is_empty() => Some(text.clone()),
        Some(Json::Number(number)) => Some(number.to_string()),
        _ => None,
    }
}

/// Reads a row's stored values for the columns an origin declares, giving `None` when
/// the row is not there or the origin declares nothing by hand.
pub(crate) async fn row_values(
    conn: &mut PgConnection,
    origin: &Origin,
    row: &RowRef,
) -> anyhow::Result<Option<Json>> {
    let Some(decl) = origin_declaration(conn, origin).await? else {
        return Ok(None);
    };
    if row.table != decl.table {
        return Ok(None);
    }
    let key_columns = table_key_columns(conn, &decl.table).await?;
    if key_columns.is_empty() {
        return Ok(None);
    }
    let key = match &row.key {
        Json::Object(key) => key,
        _ => return Ok(None),
    };
    if key.len() != key_columns.len()
        || key_columns.iter().any(|column| !key.contains_key(column))
        || key
            .values()
            .any(|value| matches!(value, Json::Null | Json::Array(_) | Json::Object(_)))
    {
        return Ok(None);
    }
    let mut columns: Vec<&str> = Vec::new();
    for column in &decl.columns {
        if !columns.contains(&column.table_column.as_str()) {
            columns.push(&column.table_column);
        }
    }
    let table = quote_ident(&decl.table);
    let select = if columns.is_empty() {
        "'{}'::jsonb".to_string()
    } else {
        let pairs = columns
            .iter()
            .map(|column| {
                format!(
                    "{}, to_jsonb(t.{})",
                    quote_literal(column),
                    quote_ident(column)
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        format!("jsonb_build_object({pairs})")
    };
    let key_tuple = key_columns
        .iter()
        .map(|column| format!("t.{}", quote_ident(column)))
        .collect::<Vec<_>>()
        .join(", ");
    let key_select = key_columns
        .iter()
        .map(|column| quote_ident(column))
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "SELECT ({select})::text FROM org.{table} t \
          WHERE ({key_tuple}) = (SELECT {key_select} FROM jsonb_populate_record(NULL::org.{table}, $1::jsonb)) \
          LIMIT 1"
    );
    // Every table and column name in `sql` was checked against the catalog and quoted;
    // the key is bound.
    let values: Option<String> = match sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(row.key.to_string())
        .fetch_optional(&mut *conn)
        .await
    {
        Ok(values) => values,
        Err(sqlx::Error::Database(_)) => return Ok(None),
        Err(error) => return Err(error).context("read the row's values"),
    };
    let Some(values) = values else {
        return Ok(None);
    };
    match parse_json(&values) {
        Some(Json::Object(values)) => Ok(Some(Json::Object(values))),
        _ => anyhow::bail!("a row's values are not an object"),
    }
}

/// Where a link column points: the table, the column its key is, and the column that
/// names a row to a person.
pub(crate) struct LinkTarget {
    pub(crate) table: String,
    pub(crate) key_column: String,
    pub(crate) label_column: String,
}

/// Reads the table and columns a declared link column points at. The declared label is
/// used when the other table has it, otherwise that table's first text column.
pub(crate) async fn link_target(
    conn: &mut PgConnection,
    table: &str,
    column: &str,
    label_hint: Option<&str>,
) -> anyhow::Result<Option<LinkTarget>> {
    let found: Option<(String, String, i64)> = sqlx::query_as(
        "SELECT c2.relname::text, a2.attname::text, c2.oid::bigint \
           FROM pg_constraint con \
           JOIN pg_class c1 ON c1.oid = con.conrelid \
           JOIN pg_attribute a1 ON a1.attrelid = con.conrelid AND a1.attnum = ANY (con.conkey) \
           JOIN pg_class c2 ON c2.oid = con.confrelid \
           JOIN pg_attribute a2 ON a2.attrelid = con.confrelid AND a2.attnum = ANY (con.confkey) \
          WHERE con.contype = 'f' \
            AND c1.relnamespace = 'org'::regnamespace AND c1.relname = $1 \
            AND c1.relkind IN ('r', 'p') AND a1.attname = $2 \
            AND array_length(con.conkey, 1) = 1 AND array_length(con.confkey, 1) = 1 \
            AND c2.relnamespace = 'org'::regnamespace AND c2.relkind IN ('r', 'p') \
          ORDER BY con.conname LIMIT 1",
    )
    .bind(table)
    .bind(column)
    .fetch_optional(&mut *conn)
    .await
    .context("read the link column's foreign key")?;
    let Some((target_table, key_column, target_oid)) = found else {
        return Ok(None);
    };
    let mut label_column = None;
    if let Some(hint) = label_hint {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_attribute \
                             WHERE attrelid = $1::bigint::oid AND attname = $2 \
                               AND attnum > 0 AND NOT attisdropped)",
        )
        .bind(target_oid)
        .bind(hint)
        .fetch_one(&mut *conn)
        .await
        .context("check the link's label column")?;
        if exists {
            label_column = Some(hint.to_string());
        }
    }
    let label_column = match label_column {
        Some(label) => label,
        None => {
            let first_text: Option<String> = sqlx::query_scalar(
                "SELECT a.attname::text \
                   FROM pg_attribute a \
                   JOIN pg_type t ON t.oid = a.atttypid \
                  WHERE a.attrelid = $1::bigint::oid AND a.attnum > 0 \
                    AND NOT a.attisdropped AND t.typname IN ('text', 'varchar') \
                  ORDER BY a.attnum LIMIT 1",
            )
            .bind(target_oid)
            .fetch_optional(&mut *conn)
            .await
            .context("read the other table's first text column")?;
            first_text.unwrap_or_else(|| key_column.clone())
        }
    };
    Ok(Some(LinkTarget {
        table: target_table,
        key_column,
        label_column,
    }))
}

/// Reads the rows a declared link column can point at.
async fn options_of(
    conn: &mut PgConnection,
    origin: &Origin,
    table: &str,
    column: &str,
    search: Option<&str>,
    limit: u32,
) -> anyhow::Result<LinkOptions> {
    let empty = || LinkOptions {
        options: Vec::new(),
        more: false,
    };
    let Some(decl) = origin_declaration(conn, origin).await? else {
        return Ok(empty());
    };
    if table != decl.table {
        return Ok(empty());
    }
    let Some(declared) = decl
        .columns
        .iter()
        .find(|declared| declared.table_column == column && declared.spec.kind == FieldKind::Link)
    else {
        return Ok(empty());
    };
    let Some(target) = link_target(conn, &decl.table, column, declared.label.as_deref()).await?
    else {
        return Ok(empty());
    };
    let target_table = quote_ident(&target.table);
    let key_expr = format!("to_jsonb(t.{})", quote_ident(&target.key_column));
    let label_expr = format!(
        "coalesce(t.{}::text, '')",
        quote_ident(&target.label_column)
    );
    let effective = i64::from(limit.min(50));
    let fetch = effective + 1;
    let search = search.filter(|search| !search.is_empty());
    // Every table and column name in `sql` was checked against the catalog and quoted;
    // the search text and the limit are bound.
    let sql = format!(
        "SELECT ({key_expr})::text, {label_expr} FROM org.{target_table} t \
          WHERE $1::text IS NULL OR strpos(lower({label_expr}), lower($1::text)) > 0 \
          ORDER BY lower({label_expr}), {label_expr}, ({key_expr})::text \
          LIMIT $2"
    );
    let rows: Vec<(String, String)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(search)
        .bind(fetch)
        .fetch_all(&mut *conn)
        .await
        .context("read the link's rows")?;
    let take = usize::try_from(effective).unwrap_or(0);
    let more = rows.len() > take;
    let mut options = Vec::with_capacity(rows.len().min(take));
    for (key, label) in rows.into_iter().take(take) {
        let Some(key) = parse_json(&key) else {
            anyhow::bail!("a link row's key is not JSON");
        };
        options.push(LinkChoice { key, label });
    }
    Ok(LinkOptions { options, more })
}

/// Quotes an identifier for SQL after it has been checked against the catalog.
fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// Quotes a string as a SQL literal.
fn quote_literal(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// The key object of a row, from the JSON text `blank.list_rows` returned for it.
pub(crate) fn parse_row_key(text: Option<&str>) -> anyhow::Result<Option<Json>> {
    let Some(text) = text else {
        return Ok(None);
    };
    match parse_json(text) {
        Some(Json::Object(key)) => Ok(Some(Json::Object(key))),
        _ => anyhow::bail!("a list row key is not an object"),
    }
}
