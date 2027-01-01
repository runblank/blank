//! Which files of WhatsApp somebody may open: what they handed over themselves, and what belongs
//! to a row that they see. So a file of a chat is there only for those who see its number.

use anyhow::Context;
use sqlx::AssertSqlSafe;

use super::{WhatsAppBy, read};
use crate::Database;

/// The tables whose rows have files, how a row is told from others, and which rows have the file
/// at `$1`. A path that somebody could have written into a row themselves doesn't count.
const HAVE_FILES: [(&str, &str, &str); 10] = [
    (
        "whatsapp.messages t",
        "t.id",
        "whatsapp.files_in(t.content) <> '[]' AND whatsapp.files_in(t.content) ? $1",
    ),
    (
        "whatsapp.messages t",
        "t.id",
        "t.page IN (SELECT address FROM blank_core.whatsapp_pages WHERE picture = $1)",
    ),
    (
        "whatsapp.calls t",
        "t.id",
        "t.recording = $1 OR t.voicemail_file = $1",
    ),
    ("whatsapp.chats t", "t.id", "t.ad->'picture'->>'path' = $1"),
    (
        "whatsapp.numbers t",
        "t.name",
        "$1 IN (t.profile->'photo'->>'path', \
                t.calls->'voicemail'->'greeting'->'file'->>'path')",
    ),
    ("whatsapp.groups t", "t.id", "$1 IN (t.photo, t.new_photo)"),
    (
        "whatsapp.templates t",
        "jsonb_build_array(t.name, t.language)::text",
        "whatsapp.files_in(t.content) ? $1 OR whatsapp.files_in(t.edit) ? $1",
    ),
    (
        "whatsapp.flows t",
        "t.name",
        "jsonb_path_exists(t.screens, '$[*].parts[*] ? (@.kind == \"image\" && @.ask == $file)', \
                           jsonb_build_object('file', $1))",
    ),
    (
        "whatsapp.links t",
        "t.place::text",
        "starts_with($1, (t.content->>'qr') || '/')",
    ),
    // A list can name any file as a picture. Only Blank's own copy of one on the web counts,
    // which is known by its address and not by its size.
    (
        "whatsapp.products t",
        "t.code",
        "t.code IN (SELECT code FROM blank_core.whatsapp_catalog \
                     WHERE picture_file = $1 AND picture_looks !~ '^[0-9]+-[0-9]+$')",
    ),
];

impl Database {
    /// Keeps that the files in this folder come from the person.
    pub fn whatsapp_hand_over(
        &self,
        folder: &str,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let (db, folder) = (self.clone(), folder.to_string());
        self.run(async move {
            sqlx::query(
                "INSERT INTO blank_core.whatsapp_handed_over (folder, login) VALUES ($1, $2)",
            )
            .bind(&folder)
            .bind(db.person())
            .execute(db.core())
            .await
            .context("keep who handed over a file")?;
            Ok(())
        })
    }

    /// Whether the files in this folder come from the person.
    pub fn whatsapp_handed_over(
        &self,
        folder: &str,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let (db, folder) = (self.clone(), folder.to_string());
        self.run(async move {
            sqlx::query_scalar(
                "SELECT EXISTS (SELECT FROM blank_core.whatsapp_handed_over \
                                 WHERE folder = $1 AND login = $2)",
            )
            .bind(&folder)
            .bind(db.person())
            .fetch_one(db.core())
            .await
            .context("look who handed over a file")
        })
    }

    /// Whether the person may open the file of WhatsApp at this path.
    pub fn whatsapp_opens(
        &self,
        path: &str,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let (db, path) = (self.clone(), path.to_string());
        self.run(async move {
            let Some((folder, _)) = path.rsplit_once('/') else {
                return Ok(false);
            };
            if db.whatsapp_handed_over(folder).await? {
                return Ok(true);
            }
            for (table, key, has) in HAVE_FILES {
                // Postgres can't look for a path by its index while the owner's rules apply, so
                // Blank finds the rows and the person only says whether they see one of them.
                let rows = format!("SELECT {key} FROM {table} WHERE {has}");
                let rows: Vec<String> = sqlx::query_scalar(AssertSqlSafe(rows))
                    .bind(&path)
                    .fetch_all(db.core())
                    .await
                    .context("look what a file belongs to")?;
                if rows.is_empty() {
                    continue;
                }
                let seen = format!("SELECT EXISTS (SELECT FROM {table} WHERE {key} = ANY($1))");
                let seen = read(&db, WhatsAppBy::Person, async |conn| {
                    let seen = sqlx::query_scalar(AssertSqlSafe(seen)).bind(&rows);
                    let seen = seen.fetch_one(conn).await;
                    seen.context("look whether the person sees what a file belongs to")
                });
                if seen.await? {
                    return Ok(true);
                }
            }
            Ok(false)
        })
    }
}
