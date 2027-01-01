//! Changing a group of templates together with the templates in it.

use anyhow::Context;

use super::kept::{add_many, by_meta_id, get, save};
use super::{WhatsAppBy, WhatsAppNotAllowed, WhatsAppTemplateGroup, write};
use crate::Database;

/// The name and the language of a template, and the group it goes into, if any.
pub type WhatsAppInGroup = ([String; 2], Option<String>);

impl Database {
    /// Makes a group, changes the one named `was`, or takes it out when nothing is given for
    /// it. Then puts each of these templates where it goes. All of it or nothing.
    pub fn change_whatsapp_template_group(
        &self,
        by: WhatsAppBy,
        was: Option<&str>,
        group: Option<WhatsAppTemplateGroup>,
        templates: Vec<WhatsAppInGroup>,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let (db, was) = (self.clone(), was.map(str::to_string));
        self.run(async move {
            write(&db, by, async |conn| {
                let before: Option<WhatsAppTemplateGroup> = match &was {
                    Some(name) => get(&mut *conn, std::slice::from_ref(name), true).await?,
                    None => None,
                };
                // Postgres only passes over what the person may not touch.
                let all_or_none = by == WhatsAppBy::Person;
                if all_or_none && was.is_some() && before.is_none() {
                    return Err(WhatsAppNotAllowed.into());
                }
                match (&before, &group) {
                    (Some(before), Some(group)) => {
                        let key = [before.name.clone()];
                        save(&mut *conn, &key, before, group).await?;
                    }
                    (None, Some(group)) => {
                        add_many(&mut *conn, std::slice::from_ref(group), false).await?;
                    }
                    (_, None) => {
                        let gone =
                            sqlx::query("DELETE FROM whatsapp.template_groups WHERE name = $1")
                                .bind(&was)
                                .execute(&mut *conn)
                                .await
                                .context("take out a group of templates")?;
                        if all_or_none && gone.rows_affected() == 0 {
                            return Err(WhatsAppNotAllowed.into());
                        }
                    }
                }
                let (mut names, mut languages, mut goes) = (Vec::new(), Vec::new(), Vec::new());
                for ([name, language], group) in &templates {
                    names.push(name.as_str());
                    languages.push(language.as_str());
                    goes.push(group.as_deref());
                }
                sqlx::query(
                    "UPDATE whatsapp.templates t SET group_name = c.goes \
                       FROM unnest($1::text[], $2::text[], $3::text[]) c (name, language, goes) \
                      WHERE (t.name, t.language) = (c.name, c.language) \
                        AND t.group_name IS DISTINCT FROM c.goes",
                )
                .bind(&names)
                .bind(&languages)
                .bind(&goes)
                .execute(&mut *conn)
                .await
                .context("put templates into their groups")?;
                let stays: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM whatsapp.templates t \
                       JOIN unnest($1::text[], $2::text[], $3::text[]) c (name, language, goes) \
                         ON (t.name, t.language) = (c.name, c.language) \
                      WHERE t.group_name IS DISTINCT FROM c.goes)",
                )
                .bind(&names)
                .bind(&languages)
                .bind(&goes)
                .fetch_one(&mut *conn)
                .await
                .context("look whether templates are in their groups")?;
                if all_or_none && stays {
                    return Err(WhatsAppNotAllowed.into());
                }
                Ok(())
            })
            .await
        })
    }

    /// Takes over a group as Meta has it, with Meta's ids of its templates. It is the one with
    /// Meta's id here, or else the one with its name. Templates that Meta doesn't have yet stay
    /// in it. Gives whether anything is another way now.
    pub fn whatsapp_template_group_came(
        &self,
        mut group: WhatsAppTemplateGroup,
        templates: Vec<String>,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                let id = group.meta_id.as_deref().context("a group of Meta's")?;
                let mut here: Option<WhatsAppTemplateGroup> =
                    by_meta_id(&mut *conn, id, true).await?;
                if here.is_none() {
                    here = get(&mut *conn, std::slice::from_ref(&group.name), true).await?;
                }
                let mut changed = true;
                match &here {
                    Some(before) => {
                        if (&before.name, &before.note) == (&group.name, &group.note) {
                            group.edited_at = before.edited_at;
                        }
                        if before.name != group.name {
                            sqlx::query(
                                "DELETE FROM whatsapp.template_groups \
                                  WHERE name = $1 AND meta_id IS NULL",
                            )
                            .bind(&group.name)
                            .execute(&mut *conn)
                            .await
                            .context("make room for the name of a group")?;
                        }
                        let key = [before.name.clone()];
                        save(&mut *conn, &key, before, &group).await?;
                        changed = *before != group;
                    }
                    None => {
                        add_many(&mut *conn, std::slice::from_ref(&group), false).await?;
                    }
                }
                let moved = sqlx::query(
                    "UPDATE whatsapp.templates \
                        SET group_name = CASE WHEN meta_id = ANY($2) THEN $1 END \
                      WHERE meta_id = ANY($2) AND group_name IS DISTINCT FROM $1 \
                         OR group_name = $1 AND NOT meta_id = ANY($2)",
                )
                .bind(&group.name)
                .bind(&templates)
                .execute(&mut *conn)
                .await
                .context("put templates into the group that Meta has them in")?;
                Ok(changed || moved.rows_affected() > 0)
            })
            .await
        })
    }
}
