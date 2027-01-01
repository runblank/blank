//! Whether the person asking may do something with rows of WhatsApp, asked before Meta is told
//! of it. It is done and taken back, so that the owner's rules decide about the very change
//! that comes later, and about each row.

use anyhow::Context;
use sqlx::PgConnection;

use super::{
    WhatsAppRow,
    kept::{add_many, get, remove, save},
    not_allowed,
};
use crate::Database;

/// Does it as the person and takes it back. Gives whether all of it could be done.
async fn tried(
    db: &Database,
    work: impl AsyncFnOnce(&mut PgConnection) -> anyhow::Result<bool>,
) -> anyhow::Result<bool> {
    let mut tx = db.org().begin().await.context("begin a try in WhatsApp")?;
    let could = work(&mut tx).await;
    tx.rollback().await.context("take a try in WhatsApp back")?;
    match could {
        Err(error) if not_allowed(&error) => Ok(false),
        could => could,
    }
}

impl Database {
    /// Whether the person may add this row.
    pub fn whatsapp_may_add<T: WhatsAppRow>(
        &self,
        row: T,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            tried(&db, async |conn| {
                Ok(add_many(conn, &[row], false).await?.len() == 1)
            })
            .await
        })
    }

    /// Whether the person may make this change to every row with one of these keys.
    pub fn whatsapp_may_change<T: WhatsAppRow + Clone>(
        &self,
        mut keys: Vec<Vec<String>>,
        change: impl Fn(&mut T) + Send + Sync + 'static,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let db = self.clone();
        keys.sort_unstable();
        self.run(async move {
            tried(&db, async |conn| {
                for key in &keys {
                    let Some(before) = get::<T>(&mut *conn, key, true).await? else {
                        return Ok(false);
                    };
                    let mut row = before.clone();
                    change(&mut row);
                    save(&mut *conn, key, &before, &row).await?;
                }
                Ok(true)
            })
            .await
        })
    }

    /// Whether the person may take out every row with one of these keys.
    pub fn whatsapp_may_remove<T: WhatsAppRow>(
        &self,
        mut keys: Vec<Vec<String>>,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let db = self.clone();
        keys.sort_unstable();
        self.run(async move {
            tried(&db, async |conn| {
                for key in &keys {
                    if !remove::<T>(&mut *conn, key).await? {
                        return Ok(false);
                    }
                }
                Ok(true)
            })
            .await
        })
    }
}
