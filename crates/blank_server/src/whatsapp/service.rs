//! What only Blank's online service can do for WhatsApp: give this machine an open address
//! that Meta reaches, show the page where somebody connects a number, and hand over the key
//! Meta gave for it. No chat and no name of a customer goes there.

use std::time::Duration;

use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::store::{Stop, Store, StoreError};

/// How long the page where somebody connects a number is asked about, when the service
/// doesn't say when it ends.
const PAGE_LASTS: Duration = Duration::from_secs(60 * 60);

/// Why the service gave nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ServiceError {
    /// It can't be reached now, or it can't do this yet.
    Later,
    /// It knows nothing of what was asked about.
    Gone,
    /// It says no, or something that can't be read.
    No,
}

impl From<StoreError> for ServiceError {
    fn from(error: StoreError) -> ServiceError {
        match error {
            StoreError::Refused | StoreError::BadAnswer => ServiceError::No,
            _ => ServiceError::Later,
        }
    }
}

/// A page on which somebody connects a number. It has no `Debug`, because its address is
/// good for exactly this one try.
#[derive(Clone)]
pub(crate) struct Page {
    pub(crate) connect: String,
    pub(crate) address: String,
    /// How long it still works.
    pub(crate) lasts: Duration,
}

/// What came of a page.
pub(crate) enum Came {
    /// Nobody has finished yet.
    Waiting,
    /// Somebody closed Meta's window or said no, or Meta did.
    Failed,
    /// The key of the business for its account at Meta.
    Key { account: String, token: String },
}

/// The online service, as this machine asks it.
pub(crate) struct Service {
    store: Store,
    stop: Stop,
}

impl Service {
    pub(crate) fn new(service: crate::machine::Service) -> Service {
        Service {
            store: Store::new(service.address, service.secret_file),
            stop: Stop::new(),
        }
    }

    async fn ask(
        &self,
        method: Method,
        path: &str,
        with: Option<Value>,
    ) -> Result<Value, ServiceError> {
        let path = format!("/v1/machine/whatsapp{path}");
        let asked = self.store.ask(&self.stop, method, &path, with.as_ref());
        match asked.await? {
            (200..=299, said) => Ok(said),
            (404, _) => Err(ServiceError::Gone),
            (429 | 500..=599, _) => Err(ServiceError::Later),
            (status, _) => {
                tracing::warn!(status, "the service did not do something for WhatsApp");
                Err(ServiceError::No)
            }
        }
    }

    /// Lets Meta reach this path on this port of the machine, and nothing else on it. Gives
    /// the whole address.
    pub(crate) async fn open_door(&self, port: u16, path: &str) -> Result<String, ServiceError> {
        let with = json!({ "port": port, "path": path });
        let said = self.ask(Method::POST, "/door", Some(with)).await?;
        text(&said["address"]).ok_or(ServiceError::No)
    }

    /// Makes a page for one number, which stays on the phone or is used only in Blank.
    pub(crate) async fn begin(&self, on_phone: bool) -> Result<Page, ServiceError> {
        let with = json!({ "way": if on_phone { "phone" } else { "blank" } });
        let said = self.ask(Method::POST, "/connects", Some(with)).await?;
        let (Some(connect), Some(address)) = (text(&said["connect"]), text(&said["page"])) else {
            return Err(ServiceError::No);
        };
        if !blank_account::allowed(&address) {
            return Err(ServiceError::No);
        }
        let ends = said["ends"].as_i64().unwrap_or_default();
        let left = ends.saturating_sub(crate::shared::unix_secs() as i64);
        let lasts = match u64::try_from(left) {
            Ok(left) if left > 0 => Duration::from_secs(left).min(PAGE_LASTS),
            _ => PAGE_LASTS,
        };
        Ok(Page {
            connect,
            address,
            lasts,
        })
    }

    /// Asks what came of a page. The key is given only once.
    pub(crate) async fn take(&self, connect: &str) -> Result<Came, ServiceError> {
        #[derive(Deserialize)]
        #[serde(tag = "state", rename_all = "snake_case")]
        enum Said {
            Waiting,
            Failed,
            Done { key: String, account: String },
        }
        let path = format!("/connects/{connect}/key");
        let said = self.ask(Method::POST, &path, None).await?;
        match serde_json::from_value(said).map_err(|_| ServiceError::No)? {
            Said::Waiting => Ok(Came::Waiting),
            Said::Failed => Ok(Came::Failed),
            Said::Done { key, account } => Ok(Came::Key {
                account,
                token: key,
            }),
        }
    }

    /// Says that a page is no longer wanted.
    pub(crate) async fn cancel(&self, connect: &str) -> Result<(), ServiceError> {
        let path = format!("/connects/{connect}");
        self.ask(Method::DELETE, &path, None).await.map(drop)
    }

    /// Says that news about this account at Meta no longer belongs to this machine.
    pub(crate) async fn forget(&self, account: &str) -> Result<(), ServiceError> {
        let path = format!("/accounts/{account}");
        self.ask(Method::DELETE, &path, None).await.map(drop)
    }
}

fn text(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}
