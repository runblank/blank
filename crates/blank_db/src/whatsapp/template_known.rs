//! What has to be known of the other templates before one is saved, submitted or deleted.

use anyhow::Context;
use sqlx::AssertSqlSafe;

use super::kept::select;
use super::{WhatsAppBy, WhatsAppRow, WhatsAppTemplate, read, write};
use crate::Database;

/// What stands beside a template that is checked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WhatsAppBeside {
    /// How many templates there are, without the drafts that Meta doesn't know.
    pub at_meta: i64,
    /// The names and messages of the templates in the same language with the same words, when
    /// its variables don't count. Meta has all of them.
    pub alike: Vec<(String, String)>,
}

impl Database {
    /// A template in every language it is in, the last edited first.
    pub fn whatsapp_templates_named(
        &self,
        by: WhatsAppBy,
        name: &str,
    ) -> impl Future<Output = anyhow::Result<Vec<WhatsAppTemplate>>> + Send + 'static {
        let (db, name) = (self.clone(), name.to_string());
        self.run(async move {
            read(&db, by, async |conn| {
                let sql = format!(
                    "SELECT {} FROM whatsapp.templates t WHERE t.name = $1 \
                      ORDER BY t.edited_at DESC, t.language",
                    select("t", WhatsAppTemplate::COLUMNS)
                );
                sqlx::query_as(AssertSqlSafe(sql))
                    .bind(name)
                    .fetch_all(&mut *conn)
                    .await
                    .context("read a template in every language")
            })
            .await
        })
    }

    /// What stands beside the template with this name, language, message and footer.
    pub fn whatsapp_beside_template(
        &self,
        [name, language, text, footer]: [&str; 4],
    ) -> impl Future<Output = anyhow::Result<WhatsAppBeside>> + Send + 'static {
        let db = self.clone();
        let asked = [name, language, text, footer].map(str::to_string);
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                let at_meta = sqlx::query_scalar(
                    "SELECT count(*) FROM whatsapp.templates WHERE state <> 'draft'",
                )
                .fetch_one(&mut *conn)
                .await
                .context("count the templates")?;
                let mut alike = sqlx::query_as(
                    r"SELECT name, text FROM whatsapp.templates
                       WHERE state <> 'draft' AND name <> $1 AND language = $2
                         AND regexp_replace(text, '\{\{\w+\}\}', '{{}}', 'g')
                             = regexp_replace($3, '\{\{\w+\}\}', '{{}}', 'g')
                         AND coalesce(parts->>'footer', '') = $4
                       ORDER BY name LIMIT 20",
                );
                for value in &asked {
                    alike = alike.bind(value);
                }
                let alike = alike.fetch_all(&mut *conn).await;
                Ok(WhatsAppBeside {
                    at_meta,
                    alike: alike.context("find templates with the same message")?,
                })
            })
            .await
        })
    }

    /// The names of the flows that a button can open.
    pub fn whatsapp_published_flows(
        &self,
    ) -> impl Future<Output = anyhow::Result<Vec<String>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                sqlx::query_scalar(
                    "SELECT name FROM whatsapp.flows WHERE state = 'published' ORDER BY name",
                )
                .fetch_all(&mut *conn)
                .await
                .context("read the published flows")
            })
            .await
        })
    }

    /// The campaigns that are still to go out with a template, in one language or in any.
    pub fn whatsapp_campaigns_to_come(
        &self,
        template: &str,
        language: Option<&str>,
    ) -> impl Future<Output = anyhow::Result<Vec<String>>> + Send + 'static {
        let db = self.clone();
        let (template, language) = (template.to_string(), language.map(str::to_string));
        self.run(async move {
            read(&db, WhatsAppBy::Blank, async |conn| {
                sqlx::query_scalar(
                    "SELECT name FROM whatsapp.campaigns \
                      WHERE template = $1 AND ($2::text IS NULL OR language = $2) \
                        AND state IN ('in review', 'scheduled', 'sending', 'held', 'paused') \
                      ORDER BY goes_out_at, name",
                )
                .bind(template)
                .bind(language)
                .fetch_all(&mut *conn)
                .await
                .context("find the campaigns of a template")
            })
            .await
        })
    }

    /// Takes a template out. Once Meta had approved it, nobody can use its name for a while,
    /// so the moment is kept.
    pub fn whatsapp_template_deleted(
        &self,
        name: &str,
        language: &str,
        name_kept_since: Option<i64>,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let db = self.clone();
        let (name, language) = (name.to_string(), language.to_string());
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                let gone =
                    sqlx::query("DELETE FROM whatsapp.templates WHERE name = $1 AND language = $2")
                        .bind(&name)
                        .bind(&language)
                        .execute(&mut *conn)
                        .await
                        .context("take out a template")?;
                if let Some(at) = name_kept_since {
                    sqlx::query(
                        "INSERT INTO blank_core.whatsapp_deleted_templates AS t \
                         VALUES ($1, $2, to_timestamp($3)) ON CONFLICT (name, language) \
                         DO UPDATE SET deleted_at = greatest(t.deleted_at, EXCLUDED.deleted_at)",
                    )
                    .bind(&name)
                    .bind(&language)
                    .bind(at)
                    .execute(&mut *conn)
                    .await
                    .context("keep the name of a deleted template")?;
                }
                Ok(gone.rows_affected() > 0)
            })
            .await
        })
    }

    /// When an approved template with this name and language was last deleted.
    pub fn whatsapp_template_deleted_at(
        &self,
        name: &str,
        language: &str,
    ) -> impl Future<Output = anyhow::Result<Option<i64>>> + Send + 'static {
        let db = self.clone();
        let (name, language) = (name.to_string(), language.to_string());
        self.run(async move {
            read(&db, WhatsAppBy::Blank, async |conn| {
                sqlx::query_scalar(
                    "SELECT floor(extract(epoch FROM deleted_at))::bigint \
                       FROM blank_core.whatsapp_deleted_templates \
                      WHERE name = $1 AND language = $2",
                )
                .bind(name)
                .bind(language)
                .fetch_optional(&mut *conn)
                .await
                .context("look whether a template was deleted")
            })
            .await
        })
    }
}
