use std::sync::Arc;
use std::time::Duration;

use crate::{Database, IDLE_TIMEOUT, PersonLease, PersonSlot};

impl Database {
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
