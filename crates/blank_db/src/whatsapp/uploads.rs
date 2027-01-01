//! The files that Meta has from Blank, so that each goes up only once. Only Blank's own role
//! reaches them.

use std::{collections::BTreeMap, time::Duration};

use anyhow::Context;

use crate::Database;

impl Database {
    /// Meta's ids of these files, by where each lies in the files folder. One that went up
    /// longer ago than this counts as gone.
    pub fn whatsapp_uploads(
        &self,
        number: &str,
        files: Vec<String>,
        kept_for: Duration,
    ) -> impl Future<Output = anyhow::Result<BTreeMap<String, String>>> + Send + 'static {
        let (db, number) = (self.clone(), number.to_string());
        self.run(async move {
            let rows: Vec<(String, String)> = sqlx::query_as(
                "SELECT file, meta_id FROM blank_core.whatsapp_uploads \
                  WHERE number = $1 AND file = ANY($2) \
                    AND uploaded_at > now() - make_interval(secs => $3)",
            )
            .bind(&number)
            .bind(&files)
            .bind(kept_for.as_secs_f64())
            .fetch_all(db.core())
            .await
            .context("look which files Meta has")?;
            Ok(rows.into_iter().collect())
        })
    }

    /// Keeps Meta's id of a file that went up just now, and forgets the ones it dropped.
    pub fn whatsapp_uploaded(
        &self,
        number: &str,
        file: &str,
        meta_id: &str,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let db = self.clone();
        let (number, file) = (number.to_string(), file.to_string());
        let meta_id = meta_id.to_string();
        self.run(async move {
            sqlx::query(
                "WITH gone AS (DELETE FROM blank_core.whatsapp_uploads \
                                WHERE uploaded_at < now() - interval '30 days' \
                                  AND (number, file) <> ($1, $2)) \
                 INSERT INTO blank_core.whatsapp_uploads (number, file, meta_id) \
                 VALUES ($1, $2, $3) ON CONFLICT (number, file) \
                     DO UPDATE SET meta_id = $3, uploaded_at = now()",
            )
            .bind(&number)
            .bind(&file)
            .bind(&meta_id)
            .execute(db.core())
            .await
            .context("keep which files Meta has")?;
            Ok(())
        })
    }

    /// Forgets Meta's id of a file, for when Meta doesn't know it any more.
    pub fn whatsapp_upload_gone(
        &self,
        number: &str,
        files: Vec<String>,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let (db, number) = (self.clone(), number.to_string());
        self.run(async move {
            sqlx::query(
                "DELETE FROM blank_core.whatsapp_uploads WHERE number = $1 AND file = ANY($2)",
            )
            .bind(&number)
            .bind(&files)
            .execute(db.core())
            .await
            .context("forget which files Meta has")?;
            Ok(())
        })
    }
}
