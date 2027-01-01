//! Blank's copy of the templates at Meta: taking in what Meta lists, and taking out what it
//! no longer has.

use anyhow::Context;
use sqlx::AssertSqlSafe;

use super::kept::{add_many, save, select};
use super::{WhatsAppBy, WhatsAppRow, WhatsAppTemplate, read, write};
use crate::Database;

impl Database {
    /// Takes in templates as Meta has them, and gives the ones that are new or others now.
    /// `merge` puts one of them over the row that is there: the one with Meta's id of it, or
    /// else the one with its name and language.
    pub fn whatsapp_templates_came(
        &self,
        came: Vec<WhatsAppTemplate>,
        merge: impl Fn(&mut WhatsAppTemplate, WhatsAppTemplate) + Send + Sync + 'static,
    ) -> impl Future<Output = anyhow::Result<Vec<WhatsAppTemplate>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let of = |pick: fn(&WhatsAppTemplate) -> &str| -> Vec<String> {
                came.iter().map(|row| pick(row).to_string()).collect()
            };
            let ids = of(|row| row.meta_id.as_deref().unwrap_or_default());
            let (names, languages) = (of(|row| &row.name), of(|row| &row.language));
            write(&db, WhatsAppBy::Blank, async |conn| {
                let sql = format!(
                    "SELECT {} FROM whatsapp.templates t \
                      WHERE t.meta_id = ANY($1) OR (t.name, t.language) IN \
                            (SELECT * FROM unnest($2::text[], $3::text[])) \
                        FOR UPDATE",
                    select("t", WhatsAppTemplate::COLUMNS)
                );
                let here: Vec<WhatsAppTemplate> = sqlx::query_as(AssertSqlSafe(sql))
                    .bind(ids)
                    .bind(names)
                    .bind(languages)
                    .fetch_all(&mut *conn)
                    .await
                    .context("read the templates that Meta lists")?;
                let (mut new, mut changed) = (Vec::new(), Vec::new());
                for row in came {
                    let same_id = here.iter().find(|one| one.meta_id == row.meta_id);
                    let same_name = || {
                        here.iter()
                            .find(|one| one.name == row.name && one.language == row.language)
                    };
                    let Some(before) = same_id.or_else(same_name) else {
                        new.push(row);
                        continue;
                    };
                    let mut now = before.clone();
                    merge(&mut now, row);
                    if now != *before {
                        let key = [before.name.clone(), before.language.clone()];
                        save(&mut *conn, &key, before, &now).await?;
                        changed.push(now);
                    }
                }
                changed.append(&mut add_many(&mut *conn, &new, true).await?);
                Ok(changed)
            })
            .await
        })
    }

    /// Every flow that Meta has, by Meta's id of it and by name.
    pub fn whatsapp_flow_names(
        &self,
    ) -> impl Future<Output = anyhow::Result<Vec<(String, String)>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            read(&db, WhatsAppBy::Blank, async |conn| {
                sqlx::query_as("SELECT meta_id, name FROM whatsapp.flows WHERE meta_id IS NOT NULL")
                    .fetch_all(&mut *conn)
                    .await
                    .context("read the names of the flows")
            })
            .await
        })
    }

    /// Meta's ids of every template that is here.
    pub fn whatsapp_template_ids(
        &self,
    ) -> impl Future<Output = anyhow::Result<Vec<String>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            read(&db, WhatsAppBy::Blank, async |conn| {
                sqlx::query_scalar(
                    "SELECT meta_id FROM whatsapp.templates WHERE meta_id IS NOT NULL",
                )
                .fetch_all(&mut *conn)
                .await
                .context("read Meta's ids of the templates")
            })
            .await
        })
    }

    /// Takes out the templates with these ids, which Meta no longer has. One that was submitted
    /// before this moment and never got there is a draft again. Gives how many that were.
    pub fn whatsapp_templates_gone(
        &self,
        ids: Vec<String>,
        before: i64,
    ) -> impl Future<Output = anyhow::Result<u64>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                let gone = sqlx::query("DELETE FROM whatsapp.templates WHERE meta_id = ANY($1)")
                    .bind(&ids)
                    .execute(&mut *conn)
                    .await
                    .context("take out the templates that Meta no longer has")?;
                let back = sqlx::query(
                    "UPDATE whatsapp.templates SET state = 'draft', state_at = now() \
                      WHERE state = 'in review' AND meta_id IS NULL \
                        AND state_at < to_timestamp($1)",
                )
                .bind(before)
                .execute(&mut *conn)
                .await
                .context("make drafts of the templates Meta never got")?;
                Ok(gone.rows_affected() + back.rows_affected())
            })
            .await
        })
    }
}
