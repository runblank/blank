//! What web pages say of themselves, for the small card under a link that the business sent.

use anyhow::Context;

use crate::Database;

/// What a web page says of itself.
#[derive(Clone, PartialEq, Eq)]
pub struct WhatsAppPage {
    pub address: String,
    pub title: String,
    pub text: String,
    /// Where its picture lies in the workspace's files folder.
    pub picture: Option<String>,
}

impl Database {
    /// Those of the pages at these addresses that were read. Who may see one is known by the
    /// messages that have it, so ask only for the addresses in messages that the person sees.
    pub fn whatsapp_pages(
        &self,
        addresses: Vec<String>,
    ) -> impl Future<Output = anyhow::Result<Vec<WhatsAppPage>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            type Row = (String, String, String, Option<String>);
            let rows: Vec<Row> = sqlx::query_as(
                "SELECT address, title, text, picture FROM blank_core.whatsapp_pages \
                  WHERE address = ANY($1)",
            )
            .bind(addresses)
            .fetch_all(db.core())
            .await
            .context("read what web pages say of themselves")?;
            let page = |(address, title, text, picture): Row| WhatsAppPage {
                address,
                title,
                text,
                picture,
            };
            Ok(rows.into_iter().map(page).collect())
        })
    }

    /// Keeps what a web page says of itself.
    pub fn keep_whatsapp_page(
        &self,
        page: WhatsAppPage,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            sqlx::query(
                "INSERT INTO blank_core.whatsapp_pages (address, title, text, picture) \
                 VALUES ($1, $2, $3, $4)",
            )
            .bind(&page.address)
            .bind(&page.title)
            .bind(&page.text)
            .bind(&page.picture)
            .execute(db.core())
            .await
            .context("keep what a web page says of itself")?;
            Ok(())
        })
    }
}
