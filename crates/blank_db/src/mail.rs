//! Each person's mailbox account: the kind of mailbox they connected, its address, where
//! its next fetch goes on from, and taking it out again.

use crate::Database;
use anyhow::Context;
use serde_json::Value;

/// Which kind of mailbox a person connected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MailKind {
    Gmail,
    Outlook,
}

impl MailKind {
    /// The kind as the database keeps it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gmail => "gmail",
            Self::Outlook => "outlook",
        }
    }

    fn from_db(text: &str) -> anyhow::Result<Self> {
        match text {
            "gmail" => Ok(Self::Gmail),
            "outlook" => Ok(Self::Outlook),
            other => anyhow::bail!("unknown mail kind: {other}"),
        }
    }
}

/// One person's connected mailbox. It has no `Debug`, so that its address is never printed
/// by accident.
#[derive(Clone, PartialEq)]
pub struct MailAccount {
    /// The login of the person whose mailbox this is.
    pub person: String,
    /// Which kind of mailbox it is.
    pub kind: MailKind,
    /// The mailbox's own address.
    pub address: String,
    /// Where the provider's next fetch goes on from, as the provider names it.
    pub place: Value,
    /// When the person connected the mailbox, in seconds since 1970 (UTC).
    pub connected_at: i64,
}

impl Database {
    /// One person's mailbox account, when they have one.
    pub fn mail_account(
        &self,
        person: &str,
    ) -> impl Future<Output = anyhow::Result<Option<MailAccount>>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        self.run(async move {
            let row: Option<(String, String, String, Value, i64)> = sqlx::query_as(
                "SELECT person, kind, address, place, floor(extract(epoch FROM connected_at))::bigint \
                   FROM blank_core.mail_accounts WHERE person = $1",
            )
            .bind(&person)
            .fetch_optional(db.core())
            .await
            .context("read the person's mail account")?;
            row.map(account_from_row).transpose()
        })
    }

    /// Keeps a person's mailbox account, replacing an earlier one. When the earlier account
    /// was of another kind or address, the mail copied for it is taken out too.
    pub fn set_mail_account(
        &self,
        person: &str,
        kind: MailKind,
        address: &str,
        place: Value,
    ) -> impl Future<Output = anyhow::Result<MailAccount>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        let address = address.trim().to_lowercase();
        self.run(async move {
            let mut tx = db
                .core()
                .begin()
                .await
                .context("begin keeping the mail account")?;
            let earlier: Option<(String, String)> = sqlx::query_as(
                "SELECT kind, address FROM blank_core.mail_accounts WHERE person = $1 FOR UPDATE",
            )
            .bind(&person)
            .fetch_optional(&mut *tx)
            .await
            .context("read the earlier mail account")?;
            if let Some((old_kind, old_address)) = &earlier
                && (old_kind.as_str() != kind.as_str() || old_address.as_str() != address.as_str())
            {
                sqlx::query("DELETE FROM blank_core.mail_threads WHERE person = $1")
                    .bind(&person)
                    .execute(&mut *tx)
                    .await
                    .context("take out the mail of the earlier account")?;
            }
            let row: (String, String, String, Value, i64) = sqlx::query_as(
                "INSERT INTO blank_core.mail_accounts (person, kind, address, place) \
                 VALUES ($1, $2, $3, $4) \
                 ON CONFLICT (person) DO UPDATE \
                 SET kind = excluded.kind, address = excluded.address, place = excluded.place, \
                     connected_at = now() \
                 RETURNING person, kind, address, place, \
                           floor(extract(epoch FROM connected_at))::bigint",
            )
            .bind(&person)
            .bind(kind.as_str())
            .bind(&address)
            .bind(&place)
            .fetch_one(&mut *tx)
            .await
            .context("keep the person's mail account")?;
            tx.commit()
                .await
                .context("commit keeping the mail account")?;
            account_from_row(row)
        })
    }

    /// Moves a person's mailbox account on to `place`, after a batch of changes was kept.
    pub fn set_mail_place(
        &self,
        person: &str,
        place: Value,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        self.run(async move {
            let done =
                sqlx::query("UPDATE blank_core.mail_accounts SET place = $2 WHERE person = $1")
                    .bind(&person)
                    .bind(&place)
                    .execute(db.core())
                    .await
                    .context("move the person's mail place on")?;
            if done.rows_affected() == 0 {
                anyhow::bail!("there is no mailbox for this person");
            }
            Ok(())
        })
    }

    /// Takes a person's mailbox account out, and with it its threads, emails and
    /// attachments.
    pub fn delete_mail_account(
        &self,
        person: &str,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        self.run(async move {
            sqlx::query("DELETE FROM blank_core.mail_accounts WHERE person = $1")
                .bind(&person)
                .execute(db.core())
                .await
                .context("take the person's mail account out")?;
            Ok(())
        })
    }
}

fn account_from_row(row: (String, String, String, Value, i64)) -> anyhow::Result<MailAccount> {
    let (person, kind, address, place, connected_at) = row;
    Ok(MailAccount {
        person,
        kind: MailKind::from_db(&kind)?,
        address,
        place,
        connected_at,
    })
}
