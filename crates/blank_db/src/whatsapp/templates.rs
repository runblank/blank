//! The templates, their groups and what became of their messages.

use anyhow::Context;
use sqlx::postgres::Postgres;
use sqlx::{AssertSqlSafe, QueryBuilder};

use super::find::{WhatsAppList, WhatsAppListed};
use super::kept::{kept, select};
use super::{StoredObject, WhatsAppBy, WhatsAppRow, read};
use crate::Database;

kept! {
    "whatsapp.templates",
    "name = {} AND language = {}",
    "name language category state why text variables parts group_name @sendable_again_at \
     @editable_again_at sent read tapped moves_to @moves_on meta_id content kind quality \
     delivered !state_at !edited_at *edits @used_at moved_from @moved_at compared edit",
    /// One template. Its name and its language belong to it together. Moments are seconds
    /// since 1970 (UTC).
    #[derive(Debug)]
    pub struct WhatsAppTemplate {
        pub name: String,
        pub language: String,
        /// `Utility`, `Marketing` or `Authentication`.
        pub category: String,
        /// `draft`, `in review`, `active`, `paused`, `disabled`, `rejected` or `archived`,
        /// and why Meta says so.
        pub state: String,
        pub why: Option<String>,
        pub text: String,
        /// A sample for each variable.
        pub variables: StoredObject,
        /// Its header, footer and buttons.
        pub parts: StoredObject,
        pub group_name: Option<String>,
        pub sendable_again_at: Option<i64>,
        pub editable_again_at: Option<i64>,
        pub sent: i64,
        pub read: i64,
        pub tapped: i64,
        pub moves_to: Option<String>,
        pub moves_on: Option<i64>,
        pub meta_id: Option<String>,
        /// The whole template as the form holds it, and which kind of form that is.
        pub content: StoredObject,
        pub kind: String,
        /// `High`, `Medium`, `Low` or `pending`.
        pub quality: Option<String>,
        pub delivered: i64,
        pub state_at: i64,
        pub edited_at: i64,
        /// Each edit Meta counts, the newest last.
        pub edits: Vec<i64>,
        pub used_at: Option<i64>,
        pub moved_from: Option<String>,
        pub moved_at: Option<i64>,
        pub compared: Option<StoredObject>,
        /// What replaces it once that is submitted. Only for a template that Meta has already.
        pub edit: Option<StoredObject>,
    }
}

/// Templates by their `edited_at`, the newest first.
impl WhatsAppListed for WhatsAppTemplate {
    type Of = ();
    const LIST: WhatsAppList = WhatsAppList {
        from: "whatsapp.templates t",
        row: WhatsAppTemplate::COLUMNS,
        besides: "",
        columns: &[
            ("name", "t.name"),
            ("!other_than", "t.name"),
            ("language", "t.language"),
            ("category", "t.category"),
            ("state", "t.state"),
            ("quality", "t.quality"),
            ("text", "t.text"),
            ("kind", "t.kind"),
            // WhatsApp takes no buttons, special kinds and login codes in a group.
            (
                "for_groups",
                "(t.kind = 'Default' AND t.category <> 'Authentication' \
                 AND coalesce(t.parts->'buttons', '[]') = '[]')",
            ),
            // Meta's own template that only carries the link of a group.
            (
                "takes_group",
                r#"coalesce((t.content->'ready_types')::text LIKE '%"GROUP_ID"%', false)"#,
            ),
            ("group_name", "t.group_name"),
            (
                "asks_to_call",
                r#"(t.content->'buttons' @> '[{"kind": "may we call you"}]')"#,
            ),
            ("#sent", "t.sent"),
            ("#delivered", "t.delivered"),
            // The list shows how many of the delivered ones were read, and nothing without any.
            (
                "#read",
                "coalesce(t.read::numeric / nullif(t.delivered, 0), -1)",
            ),
            ("@edited_at", "t.edited_at"),
            // One that was never used stands behind the others when the last ones come first.
            ("@used_at", "coalesce(t.used_at, '-infinity')"),
        ],
        words: "t.name, replace(t.name, '_', ' '), t.text",
        order: "t.edited_at DESC, t.name, t.language",
    };

    fn only(_: &(), sql: &mut QueryBuilder<Postgres>) {
        sql.push("true");
    }
}

kept! {
    "whatsapp.template_days",
    "template = {} AND language = {} AND day = {}::text::date",
    "template language ~day sent delivered read replied tapped blocked $cost currency \
     added_to_cart purchases $sales",
    /// What became of a template's messages on one day.
    #[derive(Debug)]
    pub struct WhatsAppTemplateDay {
        pub template: String,
        pub language: String,
        /// As `YYYY-MM-DD`.
        pub day: String,
        pub sent: i32,
        pub delivered: i32,
        pub read: i32,
        pub replied: i32,
        pub tapped: i32,
        pub blocked: i32,
        /// In ten-thousandths of the currency.
        pub cost: i64,
        pub currency: Option<String>,
        /// What people did on the website afterwards. The sales are in ten-thousandths too.
        pub added_to_cart: i32,
        pub purchases: i32,
        pub sales: i64,
    }
}

kept! {
    "whatsapp.template_groups",
    "name = {}",
    "name note !edited_at meta_id",
    /// A group of templates whose results are read together.
    #[derive(Debug)]
    pub struct WhatsAppTemplateGroup {
        pub name: String,
        pub note: String,
        pub edited_at: i64,
        pub meta_id: Option<String>,
    }
}

impl Database {
    /// A ready template at Meta with a variable that takes this, in Meta's own words: the active
    /// one, or else the one that changed last.
    pub fn whatsapp_template_taking(
        &self,
        by: WhatsAppBy,
        takes: &str,
    ) -> impl Future<Output = anyhow::Result<Option<WhatsAppTemplate>>> + Send + 'static {
        let (db, takes) = (self.clone(), takes.to_string());
        self.run(async move {
            read(&db, by, async |conn| {
                let sql = format!(
                    "SELECT {} FROM whatsapp.templates t \
                      WHERE EXISTS (SELECT 1 FROM jsonb_each_text(t.content->'ready_types') types \
                                     WHERE types.value = $1) AND t.state <> 'draft' \
                      ORDER BY t.state <> 'active', t.state_at DESC, t.name, t.language LIMIT 1",
                    select("t", WhatsAppTemplate::COLUMNS)
                );
                sqlx::query_as(AssertSqlSafe(sql))
                    .bind(&takes)
                    .fetch_optional(&mut *conn)
                    .await
                    .context("look for a template by what it takes")
            })
            .await
        })
    }

    /// The days of one template from one day to another, both included and written as
    /// `YYYY-MM-DD`, the oldest first. A day without messages is left out.
    pub fn whatsapp_template_days(
        &self,
        name: &str,
        language: &str,
        (from, to): (&str, &str),
    ) -> impl Future<Output = anyhow::Result<Vec<WhatsAppTemplateDay>>> + Send + 'static {
        let db = self.clone();
        let asked = [name, language, from, to].map(str::to_string);
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                let sql = format!(
                    "SELECT {} FROM whatsapp.template_days t \
                      WHERE t.template = $1 AND t.language = $2 \
                        AND t.day BETWEEN $3::text::date AND $4::text::date ORDER BY t.day",
                    select("t", WhatsAppTemplateDay::COLUMNS)
                );
                let mut query = sqlx::query_as(AssertSqlSafe(sql));
                for value in &asked {
                    query = query.bind(value);
                }
                query
                    .fetch_all(&mut *conn)
                    .await
                    .context("read the days of a template")
            })
            .await
        })
    }

    /// Meta's numbers for why messages of a template failed since a day, each with how many
    /// messages it stopped, the most frequent first.
    pub fn whatsapp_template_failures(
        &self,
        name: &str,
        language: &str,
        since: &str,
    ) -> impl Future<Output = anyhow::Result<Vec<(Option<i32>, i64)>>> + Send + 'static {
        let db = self.clone();
        let asked = [name, language, since].map(str::to_string);
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                let mut query = sqlx::query_as(
                    "SELECT error, count(*) FROM whatsapp.messages \
                      WHERE template = $1 AND language = $2 AND at >= $3::text::date \
                        AND state = 'failed' \
                      GROUP BY error ORDER BY 2 DESC, 1",
                );
                for value in &asked {
                    query = query.bind(value);
                }
                query
                    .fetch_all(&mut *conn)
                    .await
                    .context("count why messages of a template failed")
            })
            .await
        })
    }

    /// Every group of templates, the last edited first, with its templates.
    pub fn whatsapp_template_groups(
        &self,
        by: WhatsAppBy,
    ) -> impl Future<Output = anyhow::Result<Vec<(WhatsAppTemplateGroup, Vec<WhatsAppTemplate>)>>>
    + Send
    + 'static {
        let db = self.clone();
        self.run(async move {
            read(&db, by, async |conn| {
                let sql = format!(
                    "SELECT {} FROM whatsapp.template_groups t ORDER BY t.edited_at DESC, t.name",
                    select("t", WhatsAppTemplateGroup::COLUMNS)
                );
                let groups: Vec<WhatsAppTemplateGroup> = sqlx::query_as(AssertSqlSafe(sql))
                    .fetch_all(&mut *conn)
                    .await
                    .context("read the groups of templates")?;
                let sql = format!(
                    "SELECT {} FROM whatsapp.templates t WHERE t.group_name IS NOT NULL \
                      ORDER BY t.delivered DESC, t.name, t.language",
                    select("t", WhatsAppTemplate::COLUMNS)
                );
                let mut templates: Vec<WhatsAppTemplate> = sqlx::query_as(AssertSqlSafe(sql))
                    .fetch_all(&mut *conn)
                    .await
                    .context("read the templates of the groups")?;
                Ok(groups
                    .into_iter()
                    .map(|group| {
                        let (own, others) = templates
                            .drain(..)
                            .partition(|t| t.group_name.as_deref() == Some(group.name.as_str()));
                        templates = others;
                        (group, own)
                    })
                    .collect())
            })
            .await
        })
    }
}
