//! What Meta says about the products it was given.

use anyhow::Context;

use super::kept::ASKED_AGAIN;
use crate::Database;
use crate::whatsapp::{WhatsAppBy, read, write};

/// How long Meta takes to have all of a product that it was given.
const SETTLES_IN: &str = "interval '10 minutes'";

/// How one product stands at Meta.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WhatsAppProductAtMeta {
    pub code: String,
    /// Meta's id of it.
    pub meta_id: String,
    /// As `whatsapp.products` has it. Missing when Meta doesn't say, which also is how a product
    /// looks that it hasn't begun to check.
    pub state: Option<String>,
    pub why: Option<String>,
    /// Meta couldn't fetch its picture.
    pub no_picture: bool,
}

impl Database {
    /// Takes over what Meta says about all products it has. What it lost goes to it again, and
    /// so does a picture it couldn't fetch. Gives whether anything here is different, and whether
    /// Meta still checks any.
    pub fn whatsapp_catalog_seen(
        &self,
        seen: Vec<WhatsAppProductAtMeta>,
    ) -> impl Future<Output = anyhow::Result<(bool, bool)>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                let all = || seen.iter();
                let codes: Vec<&String> = all().map(|product| &product.code).collect();
                let sql = format!(
                    "WITH seen AS ( \
                         SELECT s.code, s.meta_id, \
                                CASE WHEN s.state = 'rejected' AND {ASKED_AGAIN} THEN p.state \
                                     WHEN s.state IS NOT NULL THEN s.state \
                                     WHEN c.given_at > now() - {SETTLES_IN} THEN p.state \
                                     ELSE 'shown' END AS state, \
                                s.why \
                           FROM unnest($1::text[], $2::text[], $3::text[], $4::text[]) \
                                AS s (code, meta_id, state, why) \
                           JOIN whatsapp.products p USING (code) \
                           LEFT JOIN blank_core.whatsapp_catalog c USING (code) \
                          WHERE p.state <> 'not sent') \
                     UPDATE whatsapp.products p \
                        SET meta_id = s.meta_id, state = s.state, why = s.why, \
                            state_at = CASE WHEN p.state = s.state THEN p.state_at \
                                            ELSE now() END, \
                            changed_at = CASE WHEN p.state = s.state THEN p.changed_at \
                                              ELSE now() END \
                       FROM seen s \
                      WHERE s.code = p.code \
                        AND (p.meta_id, p.state, p.why) \
                            IS DISTINCT FROM (s.meta_id, s.state, s.why)"
                );
                let changed = sqlx::query(sqlx::AssertSqlSafe(sql))
                    .bind(&codes)
                    .bind(all().map(|product| &product.meta_id).collect::<Vec<_>>())
                    .bind(all().map(|product| &product.state).collect::<Vec<_>>())
                    .bind(all().map(|product| &product.why).collect::<Vec<_>>())
                    .execute(&mut *conn)
                    .await
                    .context("keep what Meta says about products")?;
                let there = all().filter(|product| !product.no_picture);
                let sql = format!(
                    "UPDATE blank_core.whatsapp_catalog SET given = NULL \
                      WHERE given IS NOT NULL AND wanted IS NOT NULL AND package IS NULL \
                        AND given_at < now() - {SETTLES_IN} AND code <> ALL($1) \
                        AND code IN (SELECT p.code FROM whatsapp.products p \
                                      WHERE p.state <> 'not sent')"
                );
                sqlx::query(sqlx::AssertSqlSafe(sql))
                    .bind(there.map(|product| &product.code).collect::<Vec<_>>())
                    .execute(&mut *conn)
                    .await
                    .context("keep which products Meta doesn't have")?;
                let checks = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM whatsapp.products WHERE state = 'in review')",
                );
                let checks: bool = checks
                    .fetch_one(conn)
                    .await
                    .context("look whether Meta checks a product")?;
                Ok((changed.rows_affected() > 0, checks))
            })
            .await
        })
    }

    /// Keeps that Meta was asked to look at a product again that it rejected.
    pub fn whatsapp_product_asked_again(
        &self,
        code: &str,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let (db, code) = (self.clone(), code.to_string());
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                sqlx::query(
                    "INSERT INTO blank_core.whatsapp_catalog (code, asked_again_at) \
                     VALUES ($1, now()) ON CONFLICT (code) DO UPDATE SET asked_again_at = now()",
                )
                .bind(&code)
                .execute(&mut *conn)
                .await
                .context("keep that Meta looks at a product again")?;
                sqlx::query(
                    "UPDATE whatsapp.products \
                        SET state = 'in review', why = NULL, state_at = now(), changed_at = now() \
                      WHERE code = $1",
                )
                .bind(&code)
                .execute(conn)
                .await
                .context("put a product in review")?;
                Ok(())
            })
            .await
        })
    }

    /// Keeps what came of a package: the products that Meta didn't take, each with why.
    pub fn whatsapp_catalog_checked(
        &self,
        package: &str,
        refused: Vec<(String, String)>,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let (db, package) = (self.clone(), package.to_string());
        self.run(async move {
            let (codes, why): (Vec<String>, Vec<String>) = refused.into_iter().unzip();
            write(&db, WhatsAppBy::Blank, async |conn| {
                sqlx::query(
                    "UPDATE whatsapp.products p \
                        SET state = 'not sent', why = r.why, state_at = now(), \
                            changed_at = now() \
                       FROM unnest($1::text[], $2::text[]) AS r (code, why) \
                       JOIN blank_core.whatsapp_catalog c ON c.code = r.code AND c.package = $3 \
                      WHERE p.code = r.code AND c.wanted = c.given",
                )
                .bind(&codes)
                .bind(&why)
                .bind(&package)
                .execute(&mut *conn)
                .await
                .context("keep which products Meta did not take")?;
                sqlx::query(
                    "UPDATE blank_core.whatsapp_catalog SET package = NULL WHERE package = $1",
                )
                .bind(&package)
                .execute(&mut *conn)
                .await
                .context("keep that Meta is done with a package")?;
                // Nothing is left to say about what is in neither place.
                sqlx::query(
                    "DELETE FROM blank_core.whatsapp_catalog c \
                      WHERE wanted IS NULL AND given IS NULL AND package IS NULL \
                        AND NOT EXISTS (SELECT 1 FROM whatsapp.products p WHERE p.code = c.code)",
                )
                .execute(conn)
                .await
                .context("forget products that are gone")?;
                Ok(())
            })
            .await
        })
    }

    /// The products are in another catalog at Meta from now on. `has` are the codes of those
    /// that it has already, when the products come from a list: what the list doesn't want there
    /// is taken out later.
    pub fn whatsapp_catalog_is_new(
        &self,
        has: Option<Vec<String>>,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                sqlx::query(
                    "UPDATE blank_core.whatsapp_catalog \
                        SET given = NULL, given_at = NULL, package = NULL",
                )
                .execute(&mut *conn)
                .await
                .context("forget what Meta was given of the catalog")?;
                let Some(has) = has else {
                    return Ok(());
                };
                sqlx::query(
                    "INSERT INTO blank_core.whatsapp_catalog (code, given) \
                     SELECT code, '{}' FROM unnest($1::text[]) code \
                     ON CONFLICT (code) DO UPDATE SET given = excluded.given",
                )
                .bind(&has)
                .execute(&mut *conn)
                .await
                .context("keep what a catalog at Meta has already")?;
                sqlx::query(
                    "UPDATE whatsapp.products \
                        SET state = 'in review', why = NULL, meta_id = NULL, state_at = now() \
                      WHERE code <> ALL ($1) \
                        AND (state <> 'not sent' \
                             OR code IN (SELECT c.code FROM blank_core.whatsapp_catalog c \
                                          WHERE c.wanted IS NOT NULL))",
                )
                .bind(&has)
                .execute(conn)
                .await
                .context("begin anew with the products of the catalog")?;
                Ok(())
            })
            .await
        })
    }

    /// Whether a file of the files folder is the picture of a product that the person sees.
    pub fn whatsapp_is_product_picture(
        &self,
        file: &str,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let (db, file) = (self.clone(), file.to_string());
        self.run(async move {
            read(&db, WhatsAppBy::Person, async |conn| {
                let found = "SELECT EXISTS (SELECT 1 FROM whatsapp.products WHERE picture = $1)";
                let found = sqlx::query_scalar(found).bind(&file).fetch_one(conn).await;
                found.context("look for the product with a picture")
            })
            .await
        })
    }

    /// Where the picture lies in the files folder that Meta knows under this name.
    pub fn whatsapp_product_picture(
        &self,
        name: &str,
    ) -> impl Future<Output = anyhow::Result<Option<String>>> + Send + 'static {
        let (db, name) = (self.clone(), name.to_string());
        self.run(async move {
            read(&db, WhatsAppBy::Blank, async |conn| {
                sqlx::query_scalar(
                    "SELECT picture_file FROM blank_core.whatsapp_catalog \
                      WHERE picture = $1 AND picture_file IS NOT NULL LIMIT 1",
                )
                .bind(&name)
                .fetch_optional(conn)
                .await
                .context("look for the picture of a product")
            })
            .await
        })
    }
}
