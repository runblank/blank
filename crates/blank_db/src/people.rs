use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use sqlx::{AssertSqlSafe, Postgres, Transaction};

use crate::{
    Account, Database, IDLE_TIMEOUT, PersonLease, PersonSlot, quote_identifier, quote_literal,
};

const LOGIN_LIMIT: usize = 40;

/// The lock every change to the workspace's people takes, so two arrivals or two teams
/// never race.
const PEOPLE_LOCK: i64 = 0x0062_6c61_6e6b;

/// How a good pass for a seat found the person it belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Arrival {
    /// The login the pass works as.
    Here(String),
    /// The pass was made before the person it names left.
    Refused,
}

/// What Postgres says of one login of the workspace: whether it may open a handle, ask the
/// AI and act as the workspace's admin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    pub login: String,
    pub can_login: bool,
    pub ai_allowed: bool,
    pub admin: bool,
}
fn clean_email(raw: &str) -> anyhow::Result<String> {
    let email = raw.trim().to_lowercase();
    let mut parts = email.split('@');
    let local = parts.next().unwrap_or("");
    let domain = parts.next().unwrap_or("");
    let plausible = !local.is_empty()
        && !domain.is_empty()
        && parts.next().is_none()
        && email.chars().count() <= 254
        && !email
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control());
    if !plausible {
        anyhow::bail!("not a plausible email address");
    }
    Ok(email)
}
fn reserved_login(name: &str) -> bool {
    matches!(name, "admin" | "org" | "ai" | "postgres")
        || name.starts_with("blank")
        || name.starts_with("pg_")
}

fn login_base(email: &str) -> String {
    let local = email.split('@').next().unwrap_or("");
    let mut base: String = local
        .chars()
        .map(|ch| {
            let ch = ch.to_ascii_lowercase();
            if ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    if !base
        .chars()
        .next()
        .is_some_and(|ch| ch.is_ascii_lowercase())
    {
        base.insert_str(0, "u_");
    }
    if base.starts_with("blank") || base.starts_with("pg_") {
        base.insert_str(0, "u_");
    }
    base.truncate(LOGIN_LIMIT);
    base
}

fn login_name(email: &str, taken: &HashSet<String>) -> String {
    let base = login_base(email);
    let mut number = 1u32;
    loop {
        let candidate = if number == 1 {
            base.clone()
        } else {
            let suffix = format!("_{number}");
            let keep = LOGIN_LIMIT.saturating_sub(suffix.len());
            let head: String = base.chars().take(keep).collect();
            format!("{head}{suffix}")
        };
        if !reserved_login(&candidate) && !taken.contains(&candidate) {
            return candidate;
        }
        number += 1;
    }
}

/// Which kind of person a row in the list is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PersonState {
    Owner,
    Invited,
    Here,
    Left,
}

impl PersonState {
    fn from_db(text: &str) -> anyhow::Result<Self> {
        match text {
            "owner" => Ok(Self::Owner),
            "invited" => Ok(Self::Invited),
            "here" => Ok(Self::Here),
            "left" => Ok(Self::Left),
            other => anyhow::bail!("unknown person state: {other}"),
        }
    }
}

/// Why an account cannot come in to the workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComeInRefusal {
    /// No person here has been invited with this account's email.
    NotInvited,
    /// The person this account belongs to has left.
    Left,
}

impl std::fmt::Display for ComeInRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotInvited => f.write_str("not invited"),
            Self::Left => f.write_str("left"),
        }
    }
}

impl std::error::Error for ComeInRefusal {}

/// One person in the workspace's list: the owner or someone in blank_core.people.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub login: String,
    pub email: Option<String>,
    pub name: Option<String>,
    pub state: PersonState,
}

type PersonRow = (String, Option<String>, Option<String>, String);

fn person_from_row(row: PersonRow) -> anyhow::Result<Person> {
    let (login, email, name, state) = row;
    Ok(Person {
        login,
        email,
        name,
        state: PersonState::from_db(&state)?,
    })
}

/// Serializes every change to the workspace's people in one transaction.
async fn lock_people(tx: &mut Transaction<'_, Postgres>) -> anyhow::Result<()> {
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(PEOPLE_LOCK)
        .execute(&mut **tx)
        .await
        .context("lock the workspace's people")?;
    Ok(())
}

/// Makes a login with no password, its comment the email it was made for.
async fn make_login(
    tx: &mut Transaction<'_, Postgres>,
    login: &str,
    email: &str,
) -> anyhow::Result<()> {
    sqlx::query("SET LOCAL ROLE org")
        .execute(&mut **tx)
        .await
        .context("switch to org to make the login")?;
    sqlx::query(AssertSqlSafe(format!(
        "CREATE ROLE {} LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION",
        quote_identifier(login)
    )))
    .execute(&mut **tx)
    .await
    .context("make the login")?;
    sqlx::query(AssertSqlSafe(format!(
        "COMMENT ON ROLE {} IS {}",
        quote_identifier(login),
        quote_literal(email)
    )))
    .execute(&mut **tx)
    .await
    .context("write the login's comment")?;
    sqlx::query("RESET ROLE")
        .execute(&mut **tx)
        .await
        .context("switch back from org")?;
    Ok(())
}

/// Writes `name` on the login when its comment still holds `email`.
async fn name_login(
    tx: &mut Transaction<'_, Postgres>,
    login: &str,
    email: &str,
    name: Option<&str>,
) -> anyhow::Result<()> {
    let Some(name) = name else {
        return Ok(());
    };
    let comment: Option<String> = sqlx::query_scalar(
        "SELECT shobj_description(r.oid, 'pg_authid') FROM pg_roles r WHERE r.rolname = $1",
    )
    .bind(login)
    .fetch_optional(&mut **tx)
    .await
    .context("read the login's comment")?
    .flatten();
    if comment.as_deref() == Some(email) && comment.as_deref() != Some(name) {
        sqlx::query("SET LOCAL ROLE org")
            .execute(&mut **tx)
            .await
            .context("switch to org to name the login")?;
        sqlx::query(AssertSqlSafe(format!(
            "COMMENT ON ROLE {} IS {}",
            quote_identifier(login),
            quote_literal(name)
        )))
        .execute(&mut **tx)
        .await
        .context("write the person's name on the login")?;
        sqlx::query("RESET ROLE")
            .execute(&mut **tx)
            .await
            .context("switch back from org")?;
    }
    Ok(())
}

/// Takes a login off Postgres: it can no longer log in and its open connections end.
async fn close_login(tx: &mut Transaction<'_, Postgres>, login: &str) -> anyhow::Result<()> {
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = $1)")
            .bind(login)
            .fetch_one(&mut **tx)
            .await
            .context("look for the login")?;
    if exists {
        sqlx::query("SET LOCAL ROLE org")
            .execute(&mut **tx)
            .await
            .context("switch to org to close the login")?;
        sqlx::query(AssertSqlSafe(format!(
            "ALTER ROLE {} NOLOGIN",
            quote_identifier(login)
        )))
        .execute(&mut **tx)
        .await
        .context("close the person's login")?;
        sqlx::query("RESET ROLE")
            .execute(&mut **tx)
            .await
            .context("switch back from org")?;
        sqlx::query("SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE usename = $1 AND pid <> pg_backend_pid()")
            .bind(login)
            .fetch_all(&mut **tx)
            .await
            .context("end the person's open connections")?;
    }
    Ok(())
}

/// Lets every person run Blank's own functions that decide what the workspace shows, as
/// themselves. Functions that run with the workspace's own rights are left as they are.
/// Done once at each start, after Blank's own SQL files, because a newer file may close a
/// function that a person besides the owner needs.
pub(crate) async fn open_blank_functions(admin: &sqlx::PgPool) -> anyhow::Result<()> {
    let sql = "DO $do$ DECLARE f regprocedure; BEGIN \
        FOR f IN SELECT p.oid::regprocedure FROM pg_catalog.pg_proc p \
          JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace \
         WHERE n.nspname = 'blank' AND NOT p.prosecdef \
           AND NOT EXISTS ( \
             SELECT 1 FROM aclexplode(coalesce(p.proacl, acldefault('f', p.proowner))) a \
              WHERE a.grantee = 0 AND a.privilege_type = 'EXECUTE') \
        LOOP EXECUTE format('GRANT EXECUTE ON ROUTINE %s TO PUBLIC', f); \
        END LOOP; END $do$;";
    sqlx::query(sql)
        .execute(admin)
        .await
        .context("open Blank's own functions to the people")?;
    Ok(())
}

impl Database {
    /// Makes the people besides the owner be exactly `emails`, and answers the logins taken off.
    pub fn set_team(
        &self,
        emails: &[String],
    ) -> impl Future<Output = anyhow::Result<Vec<String>>> + Send + 'static {
        let db = self.clone();
        let raw = emails.to_vec();
        self.run(async move {
            let mut wanted: Vec<String> = Vec::new();
            for email in &raw {
                let email = clean_email(email)?;
                if !wanted.contains(&email) {
                    wanted.push(email);
                }
            }
            let mut tx = db.inner.admin.begin().await.context("begin changing the team")?;
            lock_people(&mut tx).await?;
            let owner: Option<String> =
                sqlx::query_scalar("SELECT lower(email) FROM blank_core.owner WHERE id")
                    .fetch_optional(&mut *tx)
                    .await
                    .context("read the owner's email")?
                    .flatten();
            wanted.retain(|email| owner.as_deref() != Some(email.as_str()));
            let active: Vec<(String, String)> = sqlx::query_as(
                "SELECT login, email FROM blank_core.people WHERE left_at IS NULL FOR UPDATE",
            )
            .fetch_all(&mut *tx)
            .await
            .context("read the people here")?;
            let mut removed = Vec::new();
            let mut present = HashSet::new();
            for (login, email) in &active {
                if wanted.contains(email) {
                    present.insert(email.clone());
                    continue;
                }
                sqlx::query("UPDATE blank_core.people SET left_at = now() WHERE login = $1")
                    .bind(login)
                    .execute(&mut *tx)
                    .await
                    .context("keep when the person left")?;
                close_login(&mut tx, login).await?;
                removed.push(login.clone());
            }
            for email in wanted.iter().filter(|email| !present.contains(*email)) {
                let left: Option<String> = sqlx::query_scalar(
                    "SELECT login FROM blank_core.people WHERE email = $1 AND left_at IS NOT NULL ORDER BY left_at DESC LIMIT 1 FOR UPDATE",
                )
                .bind(email)
                .fetch_optional(&mut *tx)
                .await
                .context("look for a person who left")?;
                if let Some(login) = left {
                    let exists: bool =
                        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = $1)")
                            .bind(&login)
                            .fetch_one(&mut *tx)
                            .await
                            .context("look for the login")?;
                    if exists {
                        sqlx::query("SET LOCAL ROLE org")
                            .execute(&mut *tx)
                            .await
                            .context("switch to org to let the login back")?;
                        sqlx::query(AssertSqlSafe(format!(
                            "ALTER ROLE {} LOGIN",
                            quote_identifier(&login)
                        )))
                        .execute(&mut *tx)
                        .await
                        .context("let the person come back")?;
                        sqlx::query("RESET ROLE")
                            .execute(&mut *tx)
                            .await
                            .context("switch back from org")?;
                    } else {
                        make_login(&mut tx, &login, email).await?;
                    }
                    sqlx::query(
                        "UPDATE blank_core.people SET left_at = NULL, invited_at = now() WHERE login = $1",
                    )
                    .bind(&login)
                    .execute(&mut *tx)
                    .await
                    .context("bring the person back")?;
                } else {
                    let taken: HashSet<String> = sqlx::query_scalar::<_, String>(
                        "SELECT rolname::text FROM pg_roles UNION SELECT word FROM pg_get_keywords() WHERE catcode = 'R' UNION VALUES ('public'), ('none')",
                    )
                    .fetch_all(&mut *tx)
                    .await
                    .context("read the login names Postgres keeps")?
                    .into_iter()
                    .collect();
                    let login = login_name(email, &taken);
                    make_login(&mut tx, &login, email).await?;
                    sqlx::query("INSERT INTO blank_core.people (login, email) VALUES ($1, $2)")
                        .bind(&login)
                        .bind(email)
                        .execute(&mut *tx)
                        .await
                        .context("invite the person")?;
                }
            }
            tx.commit().await.context("commit changing the team")?;
            for login in &removed {
                let slot = db.inner.people.lock().unwrap().remove(login);
                if let Some(slot) = slot
                    && let Some(lease) = slot.lease.upgrade()
                {
                    lease.pool.close().await;
                }
            }
            Ok(removed)
        })
    }
    /// What Postgres says of every login named, all asked in one question.
    pub fn standings(
        &self,
        logins: &[String],
    ) -> impl Future<Output = anyhow::Result<Vec<Standing>>> + Send + 'static {
        let db = self.clone();
        let logins = logins.to_vec();
        self.run(async move {
            let rows: Vec<(String, bool, bool, bool)> = sqlx::query_as(
                "SELECT l, \
                        r.rolname IS NOT NULL AND r.rolcanlogin \
                            AND (r.rolvaliduntil IS NULL OR r.rolvaliduntil > now()) \
                            AND NOT r.rolsuper AND l NOT IN ('blank_core', 'org') \
                            AND NOT EXISTS (SELECT 1 FROM blank_core.people p \
                                             WHERE p.login = l AND p.left_at IS NOT NULL), \
                        r.rolname IS NOT NULL \
                            AND pg_has_role(r.rolname, 'ai', 'USAGE'), \
                        r.rolname IS NOT NULL \
                            AND pg_has_role(r.rolname, 'org', 'SET') \
                   FROM unnest($1::text[]) AS l \
                   LEFT JOIN pg_roles r ON r.rolname = l",
            )
            .bind(&logins)
            .fetch_all(&db.inner.admin)
            .await
            .context("read where each login stands")?;
            Ok(rows
                .into_iter()
                .map(|(login, can_login, ai_allowed, admin)| Standing {
                    login,
                    can_login,
                    ai_allowed,
                    admin,
                })
                .collect())
        })
    }

    /// The people of the workspace: the owner first, then the others in the order they
    /// were invited, each with their login, email, name and which kind of person they are.
    pub fn people(&self) -> impl Future<Output = anyhow::Result<Vec<Person>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let rows: Vec<PersonRow> = sqlx::query_as(
                "SELECT t.login, t.email, t.name, t.state \
                   FROM ( \
                         SELECT 'admin'::text AS login, lower(o.email) AS email, o.name AS name, \
                                'owner'::text AS state, 0 AS place, \
                                timestamp 'epoch' AS invited_at, 'admin'::text AS tie \
                           FROM blank_core.owner o WHERE o.id \
                         UNION ALL \
                         SELECT p.login, p.email, p.name, \
                                CASE WHEN p.left_at IS NOT NULL THEN 'left' \
                                     WHEN p.joined_at IS NOT NULL THEN 'here' \
                                     ELSE 'invited' END, \
                                1, p.invited_at, p.login \
                           FROM blank_core.people p \
                   ) t \
                  ORDER BY t.place, t.invited_at, t.tie",
            )
            .fetch_all(db.core())
            .await
            .context("read the people")?;
            rows.into_iter().map(person_from_row).collect()
        })
    }

    /// Invites an email address to work in the workspace: trims and lower-cases it, checks
    /// that it is a plausible address and not the owner's, and makes a login named after
    /// its part before the `@` when no person with that email is here or was invited.
    pub fn invite(
        &self,
        email: &str,
    ) -> impl Future<Output = anyhow::Result<Person>> + Send + 'static {
        let raw = email.to_string();
        let db = self.clone();
        self.run(async move {
            let email = clean_email(&raw)?;
            let mut tx = db
                .inner
                .admin
                .begin()
                .await
                .context("begin the invitation")?;
            lock_people(&mut tx).await?;
            let owner_email: Option<String> =
                sqlx::query_scalar("SELECT lower(email) FROM blank_core.owner WHERE id")
                    .fetch_optional(&mut *tx)
                    .await
                    .context("read the owner's email")?;
            if owner_email.as_deref() == Some(email.as_str()) {
                anyhow::bail!("The owner's own email address is refused.");
            }
            let active: Option<PersonRow> = sqlx::query_as(
                "SELECT login, email, name, \
                        CASE WHEN joined_at IS NOT NULL THEN 'here' ELSE 'invited' END \
                   FROM blank_core.people WHERE email = $1 AND left_at IS NULL",
            )
            .bind(&email)
            .fetch_optional(&mut *tx)
            .await
            .context("look for a person with that email")?;
            if let Some(row) = active {
                return person_from_row(row);
            }
            let left: Option<(String, Option<String>, bool)> = sqlx::query_as(
                "SELECT login, name, joined_at IS NOT NULL \
                   FROM blank_core.people \
                  WHERE email = $1 AND left_at IS NOT NULL \
                  ORDER BY left_at DESC LIMIT 1 FOR UPDATE",
            )
            .bind(&email)
            .fetch_optional(&mut *tx)
            .await
            .context("look for a person who left")?;
            if let Some((login, name, joined)) = left {
                sqlx::query("SET LOCAL ROLE org")
                    .execute(&mut *tx)
                    .await
                    .context("switch to org to let the login back")?;
                sqlx::query(AssertSqlSafe(format!(
                    "ALTER ROLE {} LOGIN",
                    quote_identifier(&login)
                )))
                .execute(&mut *tx)
                .await
                .context("let the person come back")?;
                sqlx::query("RESET ROLE")
                    .execute(&mut *tx)
                    .await
                    .context("switch back from org")?;
                sqlx::query(
                    "UPDATE blank_core.people SET left_at = NULL, invited_at = now() \
                      WHERE login = $1",
                )
                .bind(&login)
                .execute(&mut *tx)
                .await
                .context("bring the person back")?;
                tx.commit().await.context("commit the invitation")?;
                let state = if joined {
                    PersonState::Here
                } else {
                    PersonState::Invited
                };
                return Ok(Person {
                    login,
                    email: Some(email),
                    name,
                    state,
                });
            }
            let taken: HashSet<String> = sqlx::query_scalar::<_, String>(
                "SELECT rolname::text FROM pg_roles UNION SELECT word FROM pg_get_keywords() WHERE catcode = 'R' UNION VALUES ('public'), ('none')",
            )
            .fetch_all(&mut *tx)
            .await
            .context("read the login names Postgres keeps")?
            .into_iter()
            .collect();
            let login = login_name(&email, &taken);
            make_login(&mut tx, &login, &email).await?;
            sqlx::query("INSERT INTO blank_core.people (login, email) VALUES ($1, $2)")
                .bind(&login)
                .bind(&email)
                .execute(&mut *tx)
                .await
                .context("keep the person")?;
            tx.commit().await.context("commit the invitation")?;
            Ok(Person {
                login,
                email: Some(email),
                name: None,
                state: PersonState::Invited,
            })
        })
    }

    /// Lets a person with a seat come in and answers their login, or refuses an older pass for one who left.
    pub fn arrive(
        &self,
        account: Account,
        made_at: i64,
    ) -> impl Future<Output = anyhow::Result<Arrival>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let raw = account
                .email
                .as_deref()
                .context("an account has no email")?;
            let email = clean_email(raw)?;
            let name = account
                .name
                .as_deref()
                .map(str::trim)
                .filter(|name| !name.is_empty());
            let mut tx = db.inner.admin.begin().await.context("begin the arrival")?;
            lock_people(&mut tx).await?;
            let by_account: Option<(String, String)> = sqlx::query_as(
                "SELECT login, email FROM blank_core.people WHERE account = $1 AND left_at IS NULL FOR UPDATE",
            )
            .bind(&account.id)
            .fetch_optional(&mut *tx)
            .await
            .context("look for the account's person")?;
            let active: Option<(String, String, bool)> = match by_account {
                Some((login, stored)) => Some((login, stored, true)),
                None => sqlx::query_as(
                    "SELECT login, email, false FROM blank_core.people WHERE email = $1 AND left_at IS NULL FOR UPDATE",
                )
                .bind(&email)
                .fetch_optional(&mut *tx)
                .await
                .context("look for an invited email")?,
            };
            if let Some((login, stored, by_account)) = active {
                if !by_account {
                    sqlx::query("UPDATE blank_core.people SET account = NULL WHERE account = $1 AND login <> $2")
                    .bind(&account.id)
                    .bind(&login)
                    .execute(&mut *tx)
                    .await
                    .context("take the account from a row that changed address")?;
                }
                sqlx::query(
                    "UPDATE blank_core.people SET account = CASE WHEN $2 THEN account ELSE $3 END, name = coalesce($4, name), joined_at = coalesce(joined_at, now()) WHERE login = $1",
                )
                .bind(&login)
                .bind(by_account)
                .bind(&account.id)
                .bind(name)
                .execute(&mut *tx)
                .await
                .context("record the person coming in")?;
                name_login(&mut tx, &login, &stored, name).await?;
                tx.commit().await.context("commit the arrival")?;
                return Ok(Arrival::Here(login));
            }
            let left: Option<(String, String, i64)> = sqlx::query_as(
                "SELECT login, email, floor(extract(epoch FROM left_at))::bigint FROM blank_core.people WHERE left_at IS NOT NULL AND (account = $1 OR email = $2) ORDER BY (account = $1) DESC, left_at DESC LIMIT 1 FOR UPDATE",
            )
            .bind(&account.id)
            .bind(&email)
            .fetch_optional(&mut *tx)
            .await
            .context("look for a person who left")?;
            if let Some((login, stored, left_at)) = left {
                if made_at <= left_at {
                    tx.rollback().await.context("roll back the arrival")?;
                    return Ok(Arrival::Refused);
                }
                let exists: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = $1)",
                )
                .bind(&login)
                        .fetch_one(&mut *tx)
                        .await
                        .context("look for the login")?;
                if exists {
                    sqlx::query("SET LOCAL ROLE org")
                        .execute(&mut *tx)
                        .await
                        .context("switch to org to let the login back")?;
                    sqlx::query(AssertSqlSafe(format!(
                        "ALTER ROLE {} LOGIN",
                        quote_identifier(&login)
                    )))
                    .execute(&mut *tx)
                    .await
                    .context("let the person come back")?;
                    sqlx::query("RESET ROLE")
                        .execute(&mut *tx)
                        .await
                        .context("switch back from org")?;
                } else {
                    make_login(&mut tx, &login, &email).await?;
                }
                sqlx::query("UPDATE blank_core.people SET account = NULL WHERE account = $1 AND login <> $2")
                .bind(&account.id)
                .bind(&login)
                .execute(&mut *tx)
                .await
                .context("take the account from another row")?;
                sqlx::query(
                    "UPDATE blank_core.people SET account = $2, email = $3, left_at = NULL, name = coalesce($4, name), joined_at = coalesce(joined_at, now()) WHERE login = $1",
                )
                .bind(&login)
                .bind(&account.id)
                .bind(&email)
                .bind(name)
                .execute(&mut *tx)
                .await
                .context("bring the person back")?;
                name_login(&mut tx, &login, &stored, name).await?;
                tx.commit().await.context("commit the arrival")?;
                return Ok(Arrival::Here(login));
            }
            let taken: HashSet<String> = sqlx::query_scalar::<_, String>(
                "SELECT rolname::text FROM pg_roles UNION SELECT word FROM pg_get_keywords() WHERE catcode = 'R' UNION VALUES ('public'), ('none')",
            )
            .fetch_all(&mut *tx)
            .await
            .context("read the login names Postgres keeps")?
            .into_iter()
            .collect();
            let login = login_name(&email, &taken);
            make_login(&mut tx, &login, &email).await?;
            sqlx::query(
                "INSERT INTO blank_core.people (login, email, account, name, joined_at) VALUES ($1, $2, $3, $4, now())",
            )
            .bind(&login)
            .bind(&email)
            .bind(&account.id)
            .bind(name)
            .execute(&mut *tx)
            .await
            .context("keep the person")?;
            name_login(&mut tx, &login, &email, name).await?;
            tx.commit().await.context("commit the arrival")?;
            Ok(Arrival::Here(login))
        })
    }

    /// Lets an account come in to the workspace and answers the login it works as. It is
    /// found by the account's id, else by an invited email with no account yet, which then
    /// belongs to this account for good. The name is kept and, while the login's comment is
    /// still its email, written there too. The owner's account answers `admin`.
    pub fn come_in(
        &self,
        account: Account,
    ) -> impl Future<Output = anyhow::Result<String>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            let mut tx = db.inner.admin.begin().await.context("begin the sign-in")?;
            let owner: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM blank_core.owner WHERE id AND account = $1)",
            )
            .bind(&account.id)
            .fetch_one(&mut *tx)
            .await
            .context("look for the workspace owner")?;
            if owner {
                return Ok("admin".to_string());
            }
            let email = account
                .email
                .as_deref()
                .map(|email| email.trim().to_lowercase())
                .filter(|email| !email.is_empty());
            let by_account: Option<(String, bool)> = sqlx::query_as(
                "SELECT login, left_at IS NOT NULL \
                   FROM blank_core.people WHERE account = $1 FOR UPDATE",
            )
            .bind(&account.id)
            .fetch_optional(&mut *tx)
            .await
            .context("look for the account's person")?;
            let login = match by_account {
                Some((_, true)) => return Err(ComeInRefusal::Left.into()),
                Some((login, false)) => login,
                None => {
                    let Some(email) = email.as_deref() else {
                        return Err(ComeInRefusal::NotInvited.into());
                    };
                    let by_email: Option<(String, Option<String>, bool)> = sqlx::query_as(
                        "SELECT login, account, left_at IS NOT NULL \
                           FROM blank_core.people \
                          WHERE email = $1 \
                          ORDER BY (left_at IS NULL) DESC, left_at DESC NULLS LAST \
                          LIMIT 1 FOR UPDATE",
                    )
                    .bind(email)
                    .fetch_optional(&mut *tx)
                    .await
                    .context("look for an invited email")?;
                    let Some((login, linked, left)) = by_email else {
                        return Err(ComeInRefusal::NotInvited.into());
                    };
                    if left {
                        return Err(ComeInRefusal::Left.into());
                    }
                    if linked.as_deref().is_some_and(|id| id != account.id) {
                        return Err(ComeInRefusal::NotInvited.into());
                    }
                    if linked.is_none() {
                        sqlx::query("UPDATE blank_core.people SET account = $2 WHERE login = $1")
                            .bind(&login)
                            .bind(&account.id)
                            .execute(&mut *tx)
                            .await
                            .context("bind the account to the person")?;
                    }
                    login
                }
            };
            let name = account
                .name
                .as_deref()
                .map(str::trim)
                .filter(|name| !name.is_empty());
            let stored_email: String = sqlx::query_scalar(
                "UPDATE blank_core.people \
                    SET name = coalesce($2, name), joined_at = coalesce(joined_at, now()) \
                  WHERE login = $1 RETURNING email",
            )
            .bind(&login)
            .bind(name)
            .fetch_one(&mut *tx)
            .await
            .context("record the person coming in")?;
            name_login(&mut tx, &login, &stored_email, name).await?;
            tx.commit().await.context("commit the sign-in")?;
            Ok(login)
        })
    }

    /// Takes a person off: their login can no longer log in, their open connections end and
    /// the time they left is kept. Their rows, their name in the history and their
    /// conversations stay. The owner, `admin`, cannot be taken off.
    pub fn take_off(
        &self,
        login: &str,
    ) -> impl Future<Output = anyhow::Result<()>> + Send + 'static {
        let login = login.to_string();
        let db = self.clone();
        self.run(async move {
            if login == "admin" {
                anyhow::bail!("admin cannot be taken off");
            }
            let mut tx = db
                .inner
                .admin
                .begin()
                .await
                .context("begin taking the person off")?;
            lock_people(&mut tx).await?;
            let left: Option<bool> = sqlx::query_scalar(
                "SELECT left_at IS NOT NULL FROM blank_core.people \
                  WHERE login = $1 FOR UPDATE",
            )
            .bind(&login)
            .fetch_optional(&mut *tx)
            .await
            .context("look for the person")?;
            let Some(left) = left else {
                anyhow::bail!("There is no person called {login} in this workspace.");
            };
            if !left {
                sqlx::query("UPDATE blank_core.people SET left_at = now() WHERE login = $1")
                    .bind(&login)
                    .execute(&mut *tx)
                    .await
                    .context("keep when the person left")?;
                let exists: bool =
                    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = $1)")
                        .bind(&login)
                        .fetch_one(&mut *tx)
                        .await
                        .context("look for the login")?;
                if exists {
                    sqlx::query("SET LOCAL ROLE org")
                        .execute(&mut *tx)
                        .await
                        .context("switch to org to close the login")?;
                    sqlx::query(AssertSqlSafe(format!(
                        "ALTER ROLE {} NOLOGIN",
                        quote_identifier(&login)
                    )))
                    .execute(&mut *tx)
                    .await
                    .context("close the person's login")?;
                    sqlx::query("RESET ROLE")
                        .execute(&mut *tx)
                        .await
                        .context("switch back from org")?;
                    sqlx::query(
                        "SELECT pg_terminate_backend(pid) FROM pg_stat_activity \
                          WHERE usename = $1 AND pid <> pg_backend_pid()",
                    )
                    .bind(&login)
                    .fetch_all(&mut *tx)
                    .await
                    .context("end the person's open connections")?;
                }
            }
            tx.commit().await.context("commit taking the person off")?;
            let slot = db.inner.people.lock().unwrap().remove(&login);
            if let Some(slot) = slot
                && let Some(lease) = slot.lease.upgrade()
            {
                lease.pool.close().await;
            }
            Ok(())
        })
    }

    /// Opens a handle for `person`, another login in the same running workspace. It shares
    /// Blank's own records, the time zone and the lock for writes with every other handle;
    /// its connections belong to `person`. Asking again while a handle for them lives shares
    /// that handle's connections without changing its password. The login is checked as at
    /// start, with the same refusals.
    pub fn open_person(
        &self,
        person: &str,
    ) -> impl Future<Output = anyhow::Result<Database>> + Send + 'static {
        self.open_person_with_idle(person, IDLE_TIMEOUT)
    }

    /// Opens a handle for `person`, letting idle connections go after `idle_timeout`.
    pub fn open_person_with_idle(
        &self,
        person: &str,
        idle_timeout: Duration,
    ) -> impl Future<Output = anyhow::Result<Database>> + Send + 'static {
        let db = self.clone();
        let person = person.to_string();
        self.run(async move { db.open_person_work(&person, idle_timeout).await })
    }

    async fn open_person_work(
        &self,
        person: &str,
        idle_timeout: Duration,
    ) -> anyhow::Result<Database> {
        let inner = &self.inner;
        crate::check_person_role(&inner.admin, person).await?;
        let _opening = inner.opens.lock().await;
        {
            let people = inner.people.lock().unwrap();
            if let Some(slot) = people.get(person)
                && let Some(lease) = slot.lease.upgrade()
            {
                return Ok(Database {
                    inner: inner.clone(),
                    person: person.to_string(),
                    lease,
                });
            }
        }
        let password = crate::random_password();
        crate::set_person_password(&inner.admin, person, &password).await?;
        let pool = crate::connect_role(
            inner.port,
            person,
            &password,
            &inner.time_zone,
            idle_timeout,
        )
        .await?;
        let lease = Arc::new(PersonLease {
            inner: inner.clone(),
            person: person.to_string(),
            pool,
        });
        inner.people.lock().unwrap().insert(
            person.to_string(),
            PersonSlot {
                lease: Arc::downgrade(&lease),
            },
        );
        Ok(Database {
            inner: inner.clone(),
            person: person.to_string(),
            lease,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn taken(names: &[&str]) -> HashSet<String> {
        names.iter().map(|name| (*name).to_string()).collect()
    }

    #[test]
    fn login_names_come_from_the_email() {
        let none = taken(&[]);
        assert_eq!(login_name("Sam@x.co", &none), "sam");
        assert_eq!(login_name("o'neil+test@x.co", &none), "o_neil_test");
        assert_eq!(login_name("123@x.co", &none), "u_123");
        assert_eq!(login_name("!!!@x.co", &none), "u____");
        assert_eq!(login_name("admin@x.co", &none), "admin_2");
        assert_eq!(login_name("ai@x.co", &none), "ai_2");
        assert_eq!(login_name("pg_x@x.co", &none), "u_pg_x");
        assert_eq!(login_name("blanky@x.co", &none), "u_blanky");
        assert_eq!(login_name("public@x.co", &taken(&["public"])), "public_2");
        assert_eq!(login_name("sam@x.co", &taken(&["sam"])), "sam_2");
        assert_eq!(login_name("sam@x.co", &taken(&["sam", "sam_2"])), "sam_3");
        let long = format!("{}@x.co", "a".repeat(80));
        assert_eq!(login_name(&long, &none), "a".repeat(40));
        let mut names = HashSet::new();
        names.insert("a".repeat(40));
        assert_eq!(login_name(&long, &names), format!("{}_2", "a".repeat(38)));
    }
}
