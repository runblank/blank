//! What Blank keeps of each product and what Meta was given of it. Only Blank's own role
//! reaches the second.

use anyhow::Context;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, FromRow, PgConnection, Row};

use crate::Database;
use crate::whatsapp::{Stored, WhatsAppBy, WhatsAppProduct, kept::select, read, write};

/// How many products are written at once.
const TOGETHER: usize = 1_000;

/// Whether Meta was asked about a product `c` again and may still be looking at it.
pub(super) const ASKED_AGAIN: &str = "c.asked_again_at > now() - interval '2 days'";

/// A product with what Meta should have of it.
#[derive(Clone, Default, PartialEq)]
pub struct WhatsAppInCatalog {
    pub product: WhatsAppProduct,
    /// Nothing when it can't go to Meta.
    pub wanted: Option<Value>,
    /// Meta was given something of it.
    pub given: bool,
    /// Somebody asked Meta a while ago to look at it again after it was rejected.
    pub asked_again: bool,
    pub picture: Option<WhatsAppProductPicture>,
}

/// The picture of a product, which Meta fetches from here.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WhatsAppProductPicture {
    /// Where it lies in the workspace's files folder.
    pub file: String,
    /// Another word as soon as the file is a different one.
    pub looks: String,
    /// The name it has for Meta.
    pub name: String,
}

impl Database {
    /// Every product of the catalog.
    pub fn whatsapp_in_catalog(
        &self,
    ) -> impl Future<Output = anyhow::Result<Vec<WhatsAppInCatalog>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            read(&db, WhatsAppBy::Blank, async |conn| {
                let sql = format!(
                    "SELECT {}, c.wanted, c.given IS NOT NULL AS has_it, \
                            coalesce({ASKED_AGAIN}, false) AS asked_again, c.picture_file, \
                            c.picture_looks, c.picture AS picture_name \
                       FROM whatsapp.products t \
                       LEFT JOIN blank_core.whatsapp_catalog c USING (code)",
                    select("t", <WhatsAppProduct as crate::WhatsAppRow>::COLUMNS)
                );
                let rows = sqlx::query(AssertSqlSafe(sql)).fetch_all(conn).await;
                let rows = rows.context("read the catalog")?.into_iter().map(|row| {
                    let picture = match row.try_get::<Option<String>, _>("picture_file")? {
                        Some(file) => Some(WhatsAppProductPicture {
                            file,
                            looks: row.try_get("picture_looks")?,
                            name: row.try_get("picture_name")?,
                        }),
                        None => None,
                    };
                    Ok(WhatsAppInCatalog {
                        product: WhatsAppProduct::from_row(&row)?,
                        wanted: row.try_get("wanted")?,
                        given: row.try_get("has_it")?,
                        asked_again: row.try_get("asked_again")?,
                        picture,
                    })
                });
                let rows = rows.collect::<sqlx::Result<Vec<_>>>();
                rows.context("read a product of the catalog")
            })
            .await
        })
    }

    /// Keeps products as they are now, and takes out the ones with the codes in `gone`: all of
    /// it or nothing.
    pub fn whatsapp_catalog_changed(
        &self,
        products: Vec<WhatsAppInCatalog>,
        gone: Vec<String>,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            write(&db, WhatsAppBy::Blank, async |conn| {
                for some in products.chunks(TOGETHER) {
                    keep(&mut *conn, some).await?;
                }
                sqlx::query("DELETE FROM whatsapp.products WHERE code = ANY($1)")
                    .bind(&gone)
                    .execute(&mut *conn)
                    .await
                    .context("take products out of the catalog")?;
                sqlx::query(
                    "UPDATE blank_core.whatsapp_catalog \
                        SET wanted = NULL, picture_file = NULL, picture_looks = NULL, \
                            picture = NULL \
                      WHERE code = ANY($1)",
                )
                .bind(&gone)
                .execute(conn)
                .await
                .context("keep which products Meta should no longer have")?;
                Ok(())
            })
            .await
        })
    }

    /// The products of which Meta should have something else than it was given, each with what
    /// it should have.
    pub fn whatsapp_catalog_waits(
        &self,
        most: u32,
    ) -> impl Future<Output = anyhow::Result<Vec<(String, Option<Value>)>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            sqlx::query_as(
                "SELECT code, wanted FROM blank_core.whatsapp_catalog \
                  WHERE wanted IS DISTINCT FROM given ORDER BY code LIMIT $1",
            )
            .bind(i64::from(most))
            .fetch_all(db.core())
            .await
            .context("read which products go to Meta")
        })
    }

    /// Keeps what Meta was given just now in one package, by Meta's name for it.
    pub fn whatsapp_catalog_given(
        &self,
        given: Vec<(String, Option<Value>)>,
        package: Option<String>,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let (codes, given): (Vec<String>, Vec<Option<Value>>) = given.into_iter().unzip();
            sqlx::query(
                "UPDATE blank_core.whatsapp_catalog c \
                    SET given = g.given, given_at = now(), package = $3 \
                   FROM unnest($1::text[], $2::jsonb[]) AS g (code, given) \
                  WHERE c.code = g.code",
            )
            .bind(&codes)
            .bind(&given)
            .bind(package)
            .execute(db.core())
            .await
            .context("keep what Meta was given of the catalog")?;
            Ok(())
        })
    }

    /// The packages of which Meta hasn't said yet what came of them.
    pub fn whatsapp_catalog_packages(
        &self,
    ) -> impl Future<Output = anyhow::Result<Vec<String>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            sqlx::query_scalar(
                "SELECT package FROM blank_core.whatsapp_catalog \
                  WHERE package IS NOT NULL GROUP BY package ORDER BY min(given_at)",
            )
            .fetch_all(db.core())
            .await
            .context("read the packages that Meta works on")
        })
    }
}

/// Writes products and what Meta should have of them. What Meta says of one stays as it is when
/// nothing about that changed.
async fn keep(conn: &mut PgConnection, products: &[WhatsAppInCatalog]) -> anyhow::Result<()> {
    let rows = products.iter().map(|kept| {
        let (product, picture) = (&kept.product, kept.picture.as_ref());
        json!({
            "code": product.code, "name": product.name, "price": product.price,
            "in_stock": product.in_stock, "state": product.state, "why": product.why,
            "currency": product.currency, "about": product.about, "picture": product.picture,
            "meta_id": product.meta_id, "row": product.row, "wanted": kept.wanted,
            "picture_file": picture.map(|picture| &picture.file),
            "picture_looks": picture.map(|picture| &picture.looks),
            "picture_name": picture.map(|picture| &picture.name),
        })
    });
    let rows = Stored(rows.collect::<Vec<Value>>());
    sqlx::query(
        "INSERT INTO whatsapp.products AS p \
                (code, name, price, in_stock, state, why, currency, about, picture, meta_id, row) \
         SELECT code, name, price, in_stock, state, why, currency, about, picture, meta_id, row \
           FROM jsonb_populate_recordset(NULL::whatsapp.products, $1) \
         ON CONFLICT (code) DO UPDATE \
            SET (name, price, in_stock, state, why, currency, about, picture, meta_id, row) = \
                (excluded.name, excluded.price, excluded.in_stock, excluded.state, excluded.why, \
                 excluded.currency, excluded.about, excluded.picture, excluded.meta_id, \
                 excluded.row), \
                state_at = CASE WHEN p.state = excluded.state THEN p.state_at ELSE now() END, \
                changed_at = now()",
    )
    .bind(&rows)
    .execute(&mut *conn)
    .await
    .context("keep the products of the catalog")?;
    sqlx::query(
        "INSERT INTO blank_core.whatsapp_catalog \
                (code, wanted, picture_file, picture_looks, picture) \
         SELECT code, wanted, picture_file, picture_looks, picture_name \
           FROM jsonb_to_recordset($1) AS r (code text, wanted jsonb, picture_file text, \
                                             picture_looks text, picture_name text) \
         ON CONFLICT (code) DO UPDATE \
            SET (wanted, picture_file, picture_looks, picture) = \
                (excluded.wanted, excluded.picture_file, excluded.picture_looks, \
                 excluded.picture)",
    )
    .bind(&rows)
    .execute(conn)
    .await
    .context("keep what Meta should have of the catalog")?;
    Ok(())
}
