//! Connecting a number. Somebody signs in with Meta on a page of Blank's online service, this
//! machine gets the key of their business for it, and the number is set up at Meta and here.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use blank_db::{Database, WhatsAppBy, WhatsAppNumber};
use blank_protocol::{
    Failure, Nothing, code,
    whatsapp::{AttemptOf, ConnectBegin, ConnectState, ConnectUrl, Part},
};
use rand::{RngExt, distr::Alphanumeric};

use super::{
    news,
    service::{Came, Page, ServiceError},
    set_up::{self, Chosen},
};
use crate::{person::Person, shared::Shared};

/// How often the service is asked whether somebody has finished in the browser.
const ASK_EVERY: Duration = Duration::from_secs(2);

/// How long the end of a try is kept for the window that asks about it.
const KEPT: Duration = Duration::from_secs(10 * 60);

/// What a person reads when nobody finished signing in.
const NOT_FINISHED: &str = "Signing in did not finish. Try again.";

/// What a person reads when somebody signed in and the number still isn't connected.
const NOT_SET_UP: &str = "Meta couldn't set up this number. Try again in a few minutes.";

/// What a person reads when this server has no service to connect with.
const NOT_ON_CLOUD: &str = "Your business isn't on Cloud yet.";

/// The tries to connect a number, by the word that names each.
#[derive(Default)]
pub(super) struct Tries(Mutex<HashMap<String, Try>>);

/// One try. It has no `Debug`, because it names a page.
struct Try {
    /// The login of whoever began it. Nobody else is told about it.
    login: String,
    connect: String,
    state: ConnectState,
    until: Instant,
}

impl Tries {
    fn all(&self) -> MutexGuard<'_, HashMap<String, Try>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Ends a try, when it still waits. Gives whether it did.
    fn end(&self, attempt: &str, state: ConnectState) -> bool {
        match self.all().get_mut(attempt) {
            Some(one) if one.state == ConnectState::Waiting => {
                one.state = state;
                one.until = Instant::now() + KEPT;
                true
            }
            _ => false,
        }
    }

    fn waits(&self, attempt: &str) -> bool {
        let tries = self.all();
        let found = tries.get(attempt);
        found.is_some_and(|one| one.state == ConnectState::Waiting)
    }
}

fn failed(error: anyhow::Error) -> Failure {
    Failure::new(code::FAILED, format!("{error:#}"))
}

/// Begins connecting a number and answers where the browser should go.
pub(super) async fn begin(
    shared: &Arc<Shared>,
    person: &Person,
    db: Database,
    asked: ConnectBegin,
) -> Result<ConnectUrl, Failure> {
    let number = match &asked.number {
        Some(name) => {
            let found = db.whatsapp_row::<WhatsAppNumber>(WhatsAppBy::Person, &[name]);
            Some(found.await.map_err(failed)?.ok_or_else(not_allowed)?)
        }
        None => None,
    };
    let may = match &number {
        Some(number) => {
            let works = |row: &mut WhatsAppNumber| row.state = "working".to_string();
            let key = vec![vec![number.name.clone()]];
            db.whatsapp_may_change(key, works).await
        }
        None => db.whatsapp_may_connect().await,
    };
    if !may.map_err(failed)? {
        return Err(not_allowed());
    }
    let service = shared.whatsapp.service.get();
    let service = service.ok_or_else(|| Failure::new(code::FAILED, NOT_ON_CLOUD))?;
    let not_now = |_: ServiceError| Failure::new(code::FAILED, NOT_FINISHED);
    set_up::open_door(shared).await.map_err(not_now)?;
    let page = service.begin(asked.on_phone).await.map_err(not_now)?;
    let attempt: String = rand::rng()
        .sample_iter(Alphanumeric)
        .take(24)
        .map(char::from)
        .collect();
    let now = Instant::now();
    let begun = Try {
        login: person.login().to_string(),
        connect: page.connect.clone(),
        state: ConnectState::Waiting,
        until: now + page.lasts + KEPT,
    };
    {
        let mut tries = shared.whatsapp.tries.all();
        tries.retain(|_, one| one.until > now);
        tries.insert(attempt.clone(), begun);
    }
    let url = page.address.clone();
    let chosen = Chosen {
        on_phone: asked.on_phone,
        number,
        db,
    };
    tokio::spawn(wait(shared.clone(), attempt.clone(), page, chosen));
    Ok(ConnectUrl { attempt, url })
}

fn not_allowed() -> Failure {
    Failure::new(code::FAILED, blank_db::NOT_ALLOWED)
}

/// How a try stands, for whoever began it.
pub(super) fn state(shared: &Shared, person: &Person, asked: &AttemptOf) -> ConnectState {
    let tries = shared.whatsapp.tries.all();
    let found = tries.get(&asked.attempt);
    found
        .filter(|one| one.login == person.login())
        .map(|one| one.state.clone())
        .unwrap_or_else(|| ended(NOT_FINISHED))
}

fn ended(why: &str) -> ConnectState {
    ConnectState::Failed {
        why: why.to_string(),
    }
}

/// Gives up a try. What was finished before stays.
pub(super) async fn cancel(shared: &Shared, person: &Person, asked: &AttemptOf) -> Nothing {
    let connect = {
        let tries = shared.whatsapp.tries.all();
        let mine = tries
            .get(&asked.attempt)
            .filter(|one| one.login == person.login());
        mine.map(|one| one.connect.clone())
    };
    if let Some(connect) = connect
        && shared
            .whatsapp
            .tries
            .end(&asked.attempt, ConnectState::Canceled)
        && let Some(service) = shared.whatsapp.service.get()
        && service.cancel(&connect).await == Err(ServiceError::Later)
    {
        tracing::info!("a page for connecting a number will end by itself");
    }
    Nothing {}
}

/// Waits until somebody has finished in the browser, and sets the number up.
async fn wait(shared: Arc<Shared>, attempt: String, page: Page, chosen: Chosen) {
    let tries = &shared.whatsapp.tries;
    let Some(service) = shared.whatsapp.service.get() else {
        return;
    };
    let until = Instant::now() + page.lasts;
    let state = loop {
        tokio::time::sleep(ASK_EVERY).await;
        if !tries.waits(&attempt) {
            return;
        }
        match service.take(&page.connect).await {
            Ok(Came::Waiting) | Err(ServiceError::Later) if Instant::now() < until => {}
            Ok(Came::Key { account, token }) => {
                match set_up::set_up(&shared, &chosen, &account, token).await {
                    Ok((number, phone)) => break ConnectState::Connected { number, phone },
                    Err(reason) => {
                        tracing::warn!(reason, "a WhatsApp number could not be set up");
                        break ended(NOT_SET_UP);
                    }
                }
            }
            Ok(Came::Failed) => break ended(NOT_SET_UP),
            _ => break ended(NOT_FINISHED),
        }
    };
    tries.end(&attempt, state);
    news::changed(&shared, &[Part::Standing, Part::Number], None);
}
