use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;

use crate::{Database, IDLE_TIMEOUT, PersonLease, PersonSlot};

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

impl Database {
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
