use crate::Database;
use anyhow::Context;

/// A Blank account, as the sign-in service names it. It has no derived `Debug`, so that
/// the email and name are never printed by accident.
#[derive(Clone, PartialEq, Eq)]
pub struct Account {
    /// The account's id as the sign-in service gives it, such as `user_...`.
    pub id: String,
    /// The account's email address, when known.
    pub email: Option<String>,
    /// The account's name, when known.
    pub name: Option<String>,
}

/// What claiming a workspace for an account did.
#[derive(Clone, PartialEq, Eq)]
pub enum OwnerClaim {
    /// Nobody owned the workspace; this account does now.
    Claimed(Account),
    /// This account already owned the workspace; its email and name were brought up to
    /// date.
    Updated(Account),
    /// Another account owns the workspace; nothing changed.
    OtherOwner {
        /// The owner's email address, when known.
        email: Option<String>,
    },
}

impl Database {
    /// The Blank account that owns this workspace, or `None` while nobody has claimed it.
    pub fn owner(&self) -> impl Future<Output = anyhow::Result<Option<Account>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let row: Option<(String, Option<String>, Option<String>)> =
                sqlx::query_as("SELECT account, email, name FROM blank_core.owner WHERE id")
                    .fetch_optional(db.core())
                    .await
                    .context("read the workspace owner")?;
            Ok(row.map(|(id, email, name)| Account { id, email, name }))
        })
    }

    /// Claims the workspace for an account. A workspace nobody owns is taken; the same
    /// account already owning it has its email and name brought up to date; another
    /// account owning it changes nothing and says so.
    pub fn claim_owner(
        &self,
        account: Account,
    ) -> impl Future<Output = anyhow::Result<OwnerClaim>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let inserted = sqlx::query(
                "INSERT INTO blank_core.owner (id, account, email, name) \
                 VALUES (true, $1, $2, $3) ON CONFLICT (id) DO NOTHING",
            )
            .bind(&account.id)
            .bind(&account.email)
            .bind(&account.name)
            .execute(db.core())
            .await
            .context("claim the workspace")?;
            if inserted.rows_affected() == 1 {
                return Ok(OwnerClaim::Claimed(account));
            }

            let updated = sqlx::query(
                "UPDATE blank_core.owner SET email = $1, name = $2 \
                 WHERE id AND account = $3",
            )
            .bind(&account.email)
            .bind(&account.name)
            .bind(&account.id)
            .execute(db.core())
            .await
            .context("update the workspace owner")?;
            if updated.rows_affected() == 1 {
                return Ok(OwnerClaim::Updated(account));
            }

            let email: Option<String> =
                sqlx::query_scalar("SELECT email FROM blank_core.owner WHERE id")
                    .fetch_optional(db.core())
                    .await
                    .context("read the owner's email")?
                    .flatten();
            Ok(OwnerClaim::OtherOwner { email })
        })
    }

    /// Makes `account` the owner of the workspace, whoever owned it before.
    pub fn set_owner(
        &self,
        account: Account,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            sqlx::query(
                "INSERT INTO blank_core.owner (id, account, email, name) \
                 VALUES (true, $1, $2, $3) \
                 ON CONFLICT (id) DO UPDATE \
                 SET account = excluded.account, email = excluded.email, name = excluded.name",
            )
            .bind(&account.id)
            .bind(&account.email)
            .bind(&account.name)
            .execute(db.core())
            .await
            .context("set the workspace owner")?;
            Ok(())
        })
    }

    /// Whether a change was ever approved in this workspace, or is approved now.
    pub fn has_approved_change(
        &self,
    ) -> impl Future<Output = anyhow::Result<bool>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let found: bool = sqlx::query_scalar(
                "SELECT EXISTS ( \
                     SELECT 1 FROM blank_core.audit_log \
                      WHERE action IN ('proposal.approved', 'migration.applied', 'change.applied') \
                   ) OR EXISTS (SELECT 1 FROM blank_core.proposals WHERE status = 'approved') \
                     OR EXISTS (SELECT 1 FROM blank_core.migrations WHERE status = 'applied') \
                     OR EXISTS (SELECT 1 FROM blank_core.hand_changes WHERE applied)",
            )
            .fetch_one(db.core())
            .await
            .context("ask whether a change was ever approved")?;
            Ok(found)
        })
    }
}
