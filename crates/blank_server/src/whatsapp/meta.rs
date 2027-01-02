//! Talking to Meta. Nothing else in Blank does. No key, phone number or word of a message
//! gets into a log from here.

use std::{
    io,
    path::Path,
    sync::{Mutex, PoisonError},
    time::Duration,
};

use blank_whatsapp::{Refusal, failures::NotDelivered};
use futures_util::{Stream, StreamExt, stream};
use reqwest::{Body, Client, Method, RequestBuilder, Response, Url, header, redirect::Policy};
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;

use super::key;
use crate::shared::{Shared, unix_secs};

/// What a person reads when Meta gave no answer.
pub(super) const NOT_REACHED: &str = "Blank can't reach Meta.";

/// Meta's address, with the version of it that Blank speaks.
const ADDRESS: &str = "https://graph.facebook.com/v25.0";

/// A developer's replacement for Meta's address, for a stand-in on this computer.
const ADDRESS_ENV: &str = "BLANK_META_URL";

/// How long Meta has for one answer.
const TIME_LIMIT: Duration = Duration::from_secs(30);

/// How long a file may take.
const FILE_TIME_LIMIT: Duration = Duration::from_secs(300);

/// How long Meta has to take a file of a message, which may be a large one.
const UPLOAD_LIMIT: Duration = Duration::from_secs(15 * 60);

/// The most bytes of such a file that are in memory at once.
const MOST_PART_BYTES: u64 = 64 * 1024;

/// How long Meta has to give one file.
const FILE_LIMIT: Duration = Duration::from_secs(10 * 60);

/// Where Meta's files lie.
const FILE_HOSTS: [&str; 3] = [".fbsbx.com", ".facebook.com", ".whatsapp.net"];

/// How many addresses are asked for one picture, when each says that it moved to another.
const MOST_MOVES: usize = 5;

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

    /// Fetches a photo from an address that Meta gave or that stands in a list. Anybody may see
    /// it, so no key goes along.
    pub(super) async fn fetch(&self, address: &str, most: usize) -> Option<Vec<u8>> {
        let (http, meta) = (self.http.as_ref()?, self.address.as_ref()?);
        let mut url = Url::parse(address).ok()?;
        for _ in 0..MOST_MOVES {
            // Plain `http` is only for the same stand-in that answers as Meta.
            let as_meta = url.scheme() == meta.scheme() && url.host_str() == meta.host_str();
            if url.scheme() != "https" && !as_meta {
                return None;
            }
            let answer = http.get(url.clone()).send().await.ok()?;
            if answer.status().is_success() {
                return whole(answer, most).await.ok();
            }
            // A picture on the web can have moved. No key goes along, so it can be followed.
            let moved = answer.headers().get(header::LOCATION)?;
            url = url.join(moved.to_str().ok()?).ok()?;
        }
        None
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

/// Meta's numbers for being out of service for a moment or asked too often.
const FOR_NOW: [i64; 6] = [1, 2, 4, 80_007, 131_000, 131_016];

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
    /// Whether the same question can be answered a while later.
    pub(super) fn is_for_now(&self) -> bool {
        match self {
            MetaError::NoKey => false,
            MetaError::NotReached | MetaError::NoAnswer => true,
            MetaError::No(no) => FOR_NOW.contains(&no.number),
        }
    }

    /// The same for the person whose function Meta didn't do.
    pub(super) fn refusal(&self) -> Refusal {
        Refusal::new(match self {
            MetaError::No(no) => no.why(),
            _ => NOT_REACHED.to_string(),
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

    /// Meta's address with this path behind the version.
    fn url(&self, path: &str) -> Result<Url, MetaError> {
        let mut url = self.address.clone();
        url.path_segments_mut()
            .map_err(|()| MetaError::NotReached)?
            .pop_if_empty()
            .extend(path.split('/'));
        Ok(url)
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
        let mut url = self.url(path)?;
        // What is taken away by a list, such as blocked people, stands in the body.
        let lists = with.as_object().is_some_and(|with| {
            let mut with = with.values();
            with.any(|value| value.is_array() || value.is_object())
        });
        let in_address = method == Method::GET || method == Method::DELETE && !lists;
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

    /// How the payment of an order stands. An account can be called anything, so its name goes
    /// into the address as one piece.
    pub(super) async fn payment(
        &self,
        number: &str,
        account: &str,
        order: &str,
    ) -> Result<Value, MetaError> {
        let mut url = self.url(number)?;
        url.path_segments_mut()
            .map_err(|()| MetaError::NotReached)?
            .extend(["payments", account, order]);
        self.answer(self.http.get(url).bearer_auth(&self.key.token))
            .await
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

    /// Hands a file of a message over and gives Meta's id of it. `number` is Meta's id of the number that
    /// it is sent from.
    pub(super) async fn upload(
        &self,
        number: &str,
        at: &Path,
        (name, mime): (&str, &str),
        used_for: Option<&str>,
    ) -> Result<String, MetaError> {
        let lost = |_| MetaError::NotReached;
        let file = tokio::fs::File::open(at).await.map_err(lost)?;
        let size = file.metadata().await.map_err(lost)?.len();
        let edge = format!("blank-{:032x}", rand::random::<u128>());
        // A name can't close its own quotes or begin a line.
        let name = name.replace(['"', '\r', '\n', '\\'], "_");
        let used_for = used_for.map(|use_case| {
            format!(
                "--{edge}\r\nContent-Disposition: form-data; name=\"use_case\"\r\n\r\n\
                 {use_case}\r\n"
            )
        });
        let before = used_for.unwrap_or_default();
        let before = format!(
            "{before}--{edge}\r\nContent-Disposition: form-data; name=\"messaging_product\"\r\n\r\n\
             whatsapp\r\n--{edge}\r\nContent-Disposition: form-data; name=\"type\"\r\n\r\n\
             {mime}\r\n--{edge}\r\nContent-Disposition: form-data; name=\"file\"; \
             filename=\"{name}\"\r\nContent-Type: {mime}\r\n\r\n"
        );
        let after = format!("\r\n--{edge}--\r\n");
        let whole = before.len() as u64 + size + after.len() as u64;
        let once = |text: String| stream::once(async move { io::Result::Ok(text.into_bytes()) });
        let parts = once(before).chain(parts(file, size)).chain(once(after));
        let asked = self
            .http
            .post(self.url(&format!("{number}/media"))?)
            .bearer_auth(&self.key.token)
            .timeout(UPLOAD_LIMIT)
            .header(
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={edge}"),
            )
            .header(header::CONTENT_LENGTH, whole)
            .body(Body::wrap_stream(parts));
        let said = self.answer(asked).await?;
        let id = said["id"].as_str().map(str::to_string);
        id.ok_or(MetaError::NoAnswer)
    }

    /// Hands over what is in a flow, by Meta's id of it, and gives what Meta says about it.
    pub(super) async fn put_in_flow(&self, id: &str, inside: &Value) -> Result<Value, MetaError> {
        let parts = [
            ("name=\"name\"", b"flow.json".to_vec()),
            ("name=\"asset_type\"", b"FLOW_JSON".to_vec()),
            (
                "name=\"file\"; filename=\"flow.json\"\r\nContent-Type: application/json",
                inside.to_string().into_bytes(),
            ),
        ];
        self.form(&format!("{id}/assets"), &parts).await
    }

    /// Changes a group, by Meta's id of it: its words, and its photo, which is a JPG. Meta
    /// answers later how it went.
    pub(super) async fn change_group(
        &self,
        id: &str,
        (name, about): (Option<&str>, Option<&str>),
        photo: Option<Vec<u8>>,
    ) -> Result<Value, MetaError> {
        let Some(photo) = photo else {
            let mut with = json!({ "messaging_product": "whatsapp" });
            for (part, words) in [("subject", name), ("description", about)] {
                if let Some(words) = words {
                    with[part] = words.into();
                }
            }
            return self.ask(Method::POST, id, &with).await;
        };
        let words = [
            ("name=\"messaging_product\"", Some("whatsapp")),
            ("name=\"subject\"", name),
            ("name=\"description\"", about),
        ];
        let words = words.into_iter();
        let mut parts: Vec<_> = words
            .filter_map(|(part, words)| Some((part, words?.as_bytes().to_vec())))
            .collect();
        let of_photo = "name=\"file\"; filename=\"photo.jpg\"\r\nContent-Type: image/jpeg";
        parts.push((of_photo, photo));
        self.form(id, &parts).await
    }

    /// Sends a form with files in it, each part with what it says about itself.
    async fn form(&self, path: &str, parts: &[(&str, Vec<u8>)]) -> Result<Value, MetaError> {
        let edge = format!("blank-{:032x}", rand::random::<u128>());
        let mut whole = Vec::new();
        for (about, holds) in parts {
            let head = format!("--{edge}\r\nContent-Disposition: form-data; {about}\r\n\r\n");
            whole.extend_from_slice(head.as_bytes());
            whole.extend_from_slice(holds);
            whole.extend_from_slice(b"\r\n");
        }
        whole.extend_from_slice(format!("--{edge}--\r\n").as_bytes());
        let asked = self
            .http
            .post(self.url(path)?)
            .bearer_auth(&self.key.token)
            .timeout(FILE_TIME_LIMIT)
            .header(
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={edge}"),
            )
            .body(whole);
        self.answer(asked).await
    }

    /// Fetches a file that came in, by Meta's id of it, and writes it down. Gives what kind
    /// of file Meta says it is.
    pub(super) async fn file(
        &self,
        id: &str,
        into: &mut impl io::Write,
        most: u64,
    ) -> Result<Option<String>, MetaError> {
        let about = self.ask(Method::GET, id, &Value::Null).await?;
        let address = about["url"].as_str().and_then(|url| Url::parse(url).ok());
        let address = address.filter(|url| self.is_metas(url));
        let asked = self
            .http
            .get(address.ok_or(MetaError::NoAnswer)?)
            .bearer_auth(&self.key.token)
            .timeout(FILE_LIMIT);
        let answer = asked.send().await;
        let mut answer = answer
            .and_then(Response::error_for_status)
            .map_err(|_| MetaError::NoAnswer)?;
        let mut left = most;
        while let Some(part) = answer.chunk().await.map_err(|_| MetaError::NoAnswer)? {
            left = left
                .checked_sub(part.len() as u64)
                .ok_or(MetaError::NoAnswer)?;
            into.write_all(&part).map_err(|_| MetaError::NoAnswer)?;
        }
        Ok(about["mime_type"].as_str().map(str::to_string))
    }

    /// Whether the key may go to this address, which is where Meta says a file lies.
    fn is_metas(&self, url: &Url) -> bool {
        let same = url.scheme() == self.address.scheme()
            && url.host_str() == self.address.host_str()
            && url.port() == self.address.port();
        let host = url.host_str().unwrap_or_default();
        same || url.scheme() == "https" && FILE_HOSTS.iter().any(|own| host.ends_with(own))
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

/// The next bytes of a file, until all of it was given.
fn parts(file: tokio::fs::File, size: u64) -> impl Stream<Item = io::Result<Vec<u8>>> + Send {
    stream::try_unfold((file, size), async |(mut file, left)| {
        if left == 0 {
            return Ok(None);
        }
        let mut part = vec![0; left.min(MOST_PART_BYTES) as usize];
        let count = file.read(&mut part).await?;
        if count == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        part.truncate(count);
        Ok(Some((part, (file, left - count as u64))))
    })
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
    let whole = said.get("error")?;
    // Of people who couldn't be blocked, the reason stands with each of them.
    let one = &said["block_users"]["failed_users"][0]["errors"][0];
    let error = if one.is_object() { one } else { whole };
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
