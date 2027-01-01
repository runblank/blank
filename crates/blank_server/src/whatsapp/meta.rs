//! Talking to Meta. Nothing else in Blank does. No key, phone number or word of a message
//! gets into a log from here.

use std::{
    sync::{Mutex, PoisonError},
    time::Duration,
};

use blank_whatsapp::{Refusal, failures::NotDelivered};
use reqwest::{Client, Method, RequestBuilder, Response, Url, redirect::Policy};
use serde_json::{Value, json};

use super::key;
use crate::shared::{Shared, unix_secs};

/// Meta's address, with the version of it that Blank speaks.
const ADDRESS: &str = "https://graph.facebook.com/v25.0";

/// A developer's replacement for Meta's address, for a stand-in on this computer.
const ADDRESS_ENV: &str = "BLANK_META_URL";

/// How long Meta has for one answer.
const TIME_LIMIT: Duration = Duration::from_secs(30);

/// How long a file may take.
const FILE_TIME_LIMIT: Duration = Duration::from_secs(300);

/// The most bytes one answer may have.
const MOST_ANSWER_BYTES: usize = 32 * 1024 * 1024;

/// The line to Meta that every account uses.
pub(super) struct Line {
    http: Option<Client>,
    address: Option<Url>,
    /// When Meta last answered, and whether it was out of reach after that.
    reached: Mutex<(Option<i64>, bool)>,
}

impl Line {
    pub(super) fn new() -> Line {
        // Meta never sends anybody on, and the key must not go to another address.
        let http = Client::builder()
            .timeout(TIME_LIMIT)
            .redirect(Policy::none())
            .build();
        let replaced = std::env::var(ADDRESS_ENV)
            .ok()
            .filter(|url| !url.is_empty());
        let address = allowed(replaced.as_deref());
        if address.is_none() {
            tracing::warn!("{ADDRESS_ENV} is not an address Blank may use, so Meta is not asked");
        }
        Line {
            http: http.ok(),
            address,
            reached: Mutex::default(),
        }
    }

    /// Since when Meta is out of reach, and nothing while it isn't. `known` is from when
    /// what Blank holds of Meta's is, for when Meta hasn't answered since Blank started.
    pub(super) fn out_since(&self, known: Option<i64>) -> Option<i64> {
        let (last, out) = *self.reached.lock().unwrap_or_else(PoisonError::into_inner);
        if out { last.or(known) } else { None }
    }

    /// Fetches a photo from an address that Meta gave. Anybody may see it, so no key goes
    /// along.
    pub(super) async fn fetch(&self, address: &str, most: usize) -> Option<Vec<u8>> {
        let (http, meta) = (self.http.as_ref()?, self.address.as_ref()?);
        let url = Url::parse(address).ok()?;
        // Plain `http` is only for the same stand-in that answers as Meta.
        let as_meta = url.scheme() == meta.scheme() && url.host_str() == meta.host_str();
        if url.scheme() != "https" && !as_meta {
            return None;
        }
        let answer = http.get(url).send().await.ok()?;
        if !answer.status().is_success() {
            return None;
        }
        whole(answer, most).await.ok()
    }

    /// Keeps whether Meta answered.
    fn note(&self, answered: bool) {
        let mut reached = self.reached.lock().unwrap_or_else(PoisonError::into_inner);
        reached.1 = !answered;
        if answered {
            reached.0 = i64::try_from(unix_secs()).ok();
        }
    }
}

/// The address to use. Plain `http` is only allowed for a replaced one on this computer.
fn allowed(replaced: Option<&str>) -> Option<Url> {
    let url = Url::parse(replaced.unwrap_or(ADDRESS)).ok()?;
    let here = matches!(url.host_str(), Some("127.0.0.1" | "localhost"));
    (url.scheme() == "https" || replaced.is_some() && url.scheme() == "http" && here).then_some(url)
}

/// Why Meta gave nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum MetaError {
    /// Blank has no key for the account.
    NoKey,
    /// Meta wasn't reached, so it knows nothing of what was asked.
    NotReached,
    /// Meta was reached and gave no answer that can be read. It may have done it.
    NoAnswer,
    /// Meta says no.
    No(MetaNo),
}

/// Meta's no. Its words are for a person who looks for the reason, never for a log.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct MetaNo {
    pub(super) number: i64,
    pub(super) sub: Option<i64>,
    pub(super) words: String,
    pub(super) detail: String,
}

impl MetaNo {
    /// Why, in Blank's words when it has some for this, and otherwise in Meta's own.
    pub(super) fn why(&self) -> String {
        if let Some(why) = NotDelivered::of(self.number).words() {
            return why.to_string();
        }
        let exact = !self.detail.is_empty();
        if exact { &self.detail } else { &self.words }.clone()
    }
}

impl MetaError {
    /// The same for the person whose function Meta didn't do.
    pub(super) fn refusal(&self) -> Refusal {
        Refusal::new(match self {
            MetaError::No(no) => no.why(),
            _ => "Blank can't reach Meta.".to_string(),
        })
    }
}

/// Meta, spoken to for one account.
pub(super) struct Meta<'a> {
    line: &'a Line,
    http: &'a Client,
    address: &'a Url,
    key: key::Key,
}

impl<'a> Meta<'a> {
    /// Speaks for the account with this id at Meta.
    pub(super) fn of(shared: &'a Shared, account: &str) -> Result<Meta<'a>, MetaError> {
        let line = &shared.whatsapp.meta;
        let (Some(http), Some(address)) = (&line.http, &line.address) else {
            return Err(MetaError::NotReached);
        };
        let key = shared
            .folder()
            .and_then(|folder| key::read(folder, account))
            .ok_or(MetaError::NoKey)?;
        Ok(Meta {
            line,
            http,
            address,
            key,
        })
    }

    /// Asks Meta for one thing. `path` goes on after the version, such as `1234/messages`.
    /// What is asked with goes into the address of a `GET` or `DELETE` and into the body
    /// otherwise.
    pub(super) async fn ask(
        &self,
        method: Method,
        path: &str,
        with: &Value,
    ) -> Result<Value, MetaError> {
        let mut url = self.address.clone();
        url.path_segments_mut()
            .map_err(|()| MetaError::NotReached)?
            .pop_if_empty()
            .extend(path.split('/'));
        let in_address = method == Method::GET || method == Method::DELETE;
        if in_address && let Some(with) = with.as_object().filter(|with| !with.is_empty()) {
            url.query_pairs_mut()
                .extend_pairs(with.iter().map(|(name, value)| match value {
                    Value::String(text) => (name, text.clone()),
                    other => (name, other.to_string()),
                }));
        }
        let mut asked = self.http.request(method, url).bearer_auth(&self.key.token);
        if !in_address {
            asked = asked.json(with);
        }
        self.answer(asked).await
    }

    /// Hands a file over and gives Meta's word for it, for the photo of a profile and the
    /// samples of templates.
    pub(super) async fn hand_over(
        &self,
        name: &str,
        mime: &str,
        bytes: Vec<u8>,
    ) -> Result<String, MetaError> {
        let with = json!({ "file_name": name, "file_length": bytes.len(), "file_type": mime });
        let begun = self.ask(Method::POST, "app/uploads", &with).await?;
        let place = begun["id"].as_str().ok_or(MetaError::NoAnswer)?;
        // What Meta calls an id has a signature behind it, as an address has.
        let (id, signature) = match place.split_once('?') {
            Some((id, signature)) => (id, Some(signature)),
            None => (place, None),
        };
        let mut url = self.address.clone();
        url.path_segments_mut()
            .map_err(|()| MetaError::NotReached)?
            .pop_if_empty()
            .push(id);
        url.set_query(signature);
        let asked = self
            .http
            .post(url)
            .header("Authorization", format!("OAuth {}", self.key.token))
            .header("file_offset", "0")
            .timeout(FILE_TIME_LIMIT)
            .body(bytes);
        let said = self.answer(asked).await?;
        let handle = said["h"].as_str().ok_or(MetaError::NoAnswer)?;
        Ok(handle.to_string())
    }

    /// Sends what is asked and reads what Meta says.
    async fn answer(&self, asked: RequestBuilder) -> Result<Value, MetaError> {
        let answer = asked.send().await;
        self.line.note(answer.is_ok());
        let answer = answer.map_err(|error| {
            if error.is_connect() {
                MetaError::NotReached
            } else {
                MetaError::NoAnswer
            }
        })?;
        let went_well = answer.status().is_success();
        let bytes = whole(answer, MOST_ANSWER_BYTES).await?;
        let said: Value = serde_json::from_slice(&bytes).map_err(|_| MetaError::NoAnswer)?;
        match no_in(&said) {
            Some(no) => {
                tracing::info!(number = no.number, sub = no.sub, "Meta said no");
                Err(MetaError::No(no))
            }
            None if went_well => Ok(said),
            None => Err(MetaError::NoAnswer),
        }
    }
}

/// Everything an answer holds, when it isn't more than `most` bytes.
async fn whole(mut answer: Response, most: usize) -> Result<Vec<u8>, MetaError> {
    let mut bytes = Vec::new();
    while let Some(part) = answer.chunk().await.map_err(|_| MetaError::NoAnswer)? {
        if bytes.len() + part.len() > most {
            return Err(MetaError::NoAnswer);
        }
        bytes.extend_from_slice(&part);
    }
    Ok(bytes)
}

/// The no in an answer of Meta, when it holds one.
fn no_in(said: &Value) -> Option<MetaNo> {
    let error = said.get("error")?;
    let words = |value: &Value| value.as_str().unwrap_or_default().to_string();
    let detail = match &error["error_data"]["details"] {
        Value::String(detail) => detail.clone(),
        _ => words(&error["error_user_msg"]),
    };
    Some(MetaNo {
        number: error["code"].as_i64().unwrap_or_default(),
        sub: error["error_subcode"].as_i64(),
        words: words(&error["message"]),
        detail,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_http_only_on_this_computer() {
        let ok = |url| allowed(Some(url)).is_some();
        assert!(allowed(None).is_some_and(|url| url.as_str() == ADDRESS));
        assert!(ok("http://127.0.0.1:9100/v25.0"));
        assert!(ok("http://localhost:9100"));
        assert!(ok("https://meta.example/v25.0"));
        assert!(!ok("http://meta.example/v25.0"));
        assert!(!ok("http://127.0.0.1.example/v25.0"));
        assert!(!ok("ftp://127.0.0.1/"));
        assert!(!ok("nonsense"));
    }
}
