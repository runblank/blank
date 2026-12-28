use crate::Database;
use crate::lists::read_only;
use anyhow::Context;
use blank_core::{Memory, Sheet};
use sqlx::PgConnection;

/// The kinds of sheet the workspace has.
pub(crate) async fn sheet_kinds(conn: &mut PgConnection) -> anyhow::Result<Vec<String>> {
    let kinds: Vec<String> = sqlx::query_scalar("SELECT kind FROM blank.sheets() AS kind")
        .fetch_all(&mut *conn)
        .await?;
    Ok(kinds)
}

/// Reads what the workspace says about one thing on `conn`, without the words captured
/// about it. `None` when there is no such thing, or the workspace has no sheet of that
/// kind.
pub(crate) async fn read_sheet(
    conn: &mut PgConnection,
    kind: &str,
    key: &str,
) -> anyhow::Result<Option<Sheet>> {
    let kinds = sheet_kinds(&mut *conn).await?;
    if !kinds.iter().any(|known| known == kind) {
        return Ok(None);
    }
    let built: Option<String> = sqlx::query_scalar("SELECT blank.sheet($1, $2)::text")
        .bind(kind)
        .bind(key)
        .fetch_one(&mut *conn)
        .await?;
    let mut sheet = built.as_deref().and_then(Sheet::from_json);
    if let Some(sheet) = &mut sheet {
        sheet.keep_links_to(&kinds);
        if let Some(built) = built.as_deref() {
            crate::edits::resolve_sheet(&mut *conn, built, sheet).await?;
        }
        let adds: Vec<(usize, String)> = sheet
            .groups
            .iter()
            .enumerate()
            .filter_map(|(index, group)| group.add.as_ref().map(|add| (index, add.list.clone())))
            .collect();
        for (index, list) in adds {
            let keeps = match crate::edits::list_declaration(&mut *conn, &list).await? {
                Some(declaration) => declaration.can_add,
                None => false,
            };
            if !keeps && let Some(group) = sheet.groups.get_mut(index) {
                group.add = None;
            }
        }
    }
    Ok(sheet)
}

/// Adds the words captured about one thing to `sheet`, read from Blank's core records.
pub(crate) async fn add_memory(
    db: &Database,
    sheet: &mut Sheet,
    kind: &str,
    key: &str,
) -> anyhow::Result<()> {
    let memory: Vec<(String, String, String)> =
        sqlx::query_as("SELECT day, source, quote::text FROM blank_core.memory_for($1, $2, $3)")
            .bind(db.person())
            .bind(kind)
            .bind(key)
            .fetch_all(db.core())
            .await
            .context("read what was captured about it")?;
    sheet.memory = memory
        .into_iter()
        .map(|(day, source, quote)| Memory::from_stored(day, source, &quote))
        .collect();
    Ok(())
}

impl Database {
    /// Everything the workspace says about one thing, with the words captured about it.
    /// `None` when there is no such thing, or the workspace has no sheet of that kind.
    pub fn sheet(
        &self,
        kind: impl Into<String>,
        key: impl Into<String>,
    ) -> impl Future<Output = anyhow::Result<Option<Sheet>>> + Send + 'static {
        let kind = kind.into();
        let key = key.into();
        let db = self.clone();
        self.run(async move {
            let built = read_only(&db, async |conn| read_sheet(&mut *conn, &kind, &key).await)
                .await
                .context("read the sheet")?;
            let Some(mut sheet) = built else {
                return Ok(None);
            };
            add_memory(&db, &mut sheet, &kind, &key).await?;
            Ok(Some(sheet))
        })
    }
}
