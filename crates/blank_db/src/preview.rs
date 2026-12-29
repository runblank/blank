//! Applying a waiting setup directly to the throwaway preview workspace.

use crate::Database;
use crate::dry_run;
use anyhow::Context;
use sqlx::PgConnection;

impl Database {
    /// Applies one waiting structure change's up script and, when given, its rows directly
    /// to the workspace. Nothing is recorded and no row is left on Today. Refused with the
    /// reason when the workspace's own rules refuse the change or its rows.
    pub fn apply_preview_change(
        &self,
        up: impl Into<String>,
        rows: Option<String>,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let up = up.into();
        let db = self.clone();
        self.run(async move {
            let _guard = db.inner.org_writes.lock().await;
            let mut conn = db.org().acquire().await.context("take an org connection")?;
            let result = async {
                let mut tx = sqlx::Connection::begin(&mut *conn)
                    .await
                    .context("begin the preview change transaction")?;
                sqlx::query("SET LOCAL statement_timeout = '30s'")
                    .execute(&mut *tx)
                    .await
                    .context("set the preview statement timeout")?;
                sqlx::query(
                    "SELECT set_config('role', 'org', true) \
                     WHERE pg_has_role(session_user, 'org', 'SET')",
                )
                .execute(&mut *tx)
                .await
                .context("switch to org for the preview change")?;
                let settings_before = dry_run::role_settings(&mut tx).await?;
                match dry_run::run_script(&mut tx, &up)
                    .await
                    .context("apply the preview change's up script")?
                {
                    dry_run::ScriptOutcome::Ran => {}
                    dry_run::ScriptOutcome::Refused(message) => {
                        anyhow::bail!("The change could not run: {message}")
                    }
                }
                if dry_run::role_settings(&mut tx).await? != settings_before {
                    anyhow::bail!("{}", dry_run::ROLE_SETTINGS_PROBLEM);
                }
                if let Some(rows) = rows.as_deref() {
                    apply_rows_in_tx(&mut tx, rows).await?;
                }
                tx.commit().await.context("commit the preview change")?;
                anyhow::Ok(())
            }
            .await;
            crate::close_quietly(conn).await;
            result
        })
    }

    /// Applies example rows, in the shape `propose_rows` takes, directly to the workspace
    /// and keeps them. Refused with the reason, and nothing kept, when the workspace's own
    /// rules refuse them.
    pub fn apply_preview_rows(
        &self,
        rows: impl Into<String>,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let rows = rows.into();
        let db = self.clone();
        self.run(async move {
            let _guard = db.inner.org_writes.lock().await;
            let mut conn = db.org().acquire().await.context("take an org connection")?;
            let result = async {
                let mut tx = sqlx::Connection::begin(&mut *conn)
                    .await
                    .context("begin the preview rows transaction")?;
                sqlx::query("SET LOCAL statement_timeout = '30s'")
                    .execute(&mut *tx)
                    .await
                    .context("set the preview statement timeout")?;
                sqlx::query(
                    "SELECT set_config('role', 'org', true) \
                     WHERE pg_has_role(session_user, 'org', 'SET')",
                )
                .execute(&mut *tx)
                .await
                .context("switch to org for the preview rows")?;
                apply_rows_in_tx(&mut tx, &rows).await?;
                tx.commit().await.context("commit the preview rows")?;
                anyhow::Ok(())
            }
            .await;
            crate::close_quietly(conn).await;
            result
        })
    }
}

/// Runs one list of row changes as role org and gives the refusal in plain words when the
/// workspace refuses it.
async fn apply_rows_in_tx(conn: &mut PgConnection, rows: &str) -> anyhow::Result<()> {
    match sqlx::query("SELECT blank.apply_changes($1::jsonb)")
        .bind(rows)
        .execute(&mut *conn)
        .await
    {
        Ok(_) => Ok(()),
        Err(sqlx::Error::Database(database)) => {
            anyhow::bail!("{}", dry_run::refusal_message(database.as_ref()))
        }
        Err(error) => Err(error).context("apply the preview rows"),
    }
}
