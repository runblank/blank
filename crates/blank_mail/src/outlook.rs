//! Outlook's provider: Microsoft Graph with the refresh token from Microsoft sign-in.

use std::time::{Duration, Instant};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use reqwest::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::Error;

/// The app id Blank signs in to Microsoft with. The owner fills it in.
pub const CLIENT_ID: &str = "";

/// The permissions Blank asks Microsoft for at sign-in.
pub const SCOPE: &str = "offline_access User.Read Mail.ReadWrite Mail.Send";

/// Where Microsoft Graph is reached.
const GRAPH: &str = "https://graph.microsoft.com/v1.0";

/// Where a refresh token is traded for an access token.
const TOKEN: &str = "https://login.microsoftonline.com/common/oauth2/v2.0/token";

/// How long one request to Microsoft may take.
const REQUEST_WAIT: Duration = Duration::from_secs(120);

/// How long Outlook waits between looks at the mailbox when nothing wakes it sooner.
const LOOK_EVERY: Duration = Duration::from_secs(60);

/// Asks Microsoft to name something by an id that stays the same when it moves.
const PREFER_ID: &str = "IdType=\"ImmutableId\"";

/// Where one attachment of one email is fetched from.
#[derive(Serialize, Deserialize)]
struct AttachmentPlace {
    message: String,
    attachment: String,
}

/// The access token Outlook holds now and the refresh token it renews with.
struct Tokens {
    refresh: String,
    access: Option<String>,
    good_until: Instant,
}

/// One person's Outlook mailbox, spoken to through Microsoft Graph.
pub struct Outlook {
    graph: String,
    token_url: String,
    http: reqwest::Client,
    keep: Box<dyn Fn(&str) + Send + Sync>,
    tokens: tokio::sync::Mutex<Tokens>,
}

impl Outlook {
    /// An Outlook mailbox whose sign-in is `refresh_token`. `keep` is called with every
    /// new refresh token Microsoft gives, before it is used.
    pub fn new(
        refresh_token: impl Into<String>,
        keep: impl Fn(&str) + Send + Sync + 'static,
    ) -> Outlook {
        Outlook::with_addresses(refresh_token, keep, GRAPH, TOKEN)
    }

    /// An Outlook mailbox whose Graph and token addresses are given, for a stand-in on
    /// this computer.
    pub fn with_addresses(
        refresh_token: impl Into<String>,
        keep: impl Fn(&str) + Send + Sync + 'static,
        graph: &str,
        token_url: &str,
    ) -> Outlook {
        let http = reqwest::Client::builder()
            .timeout(REQUEST_WAIT)
            .connect_timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Outlook {
            graph: graph.trim_end_matches('/').to_string(),
            token_url: token_url.to_string(),
            http,
            keep: Box::new(keep),
            tokens: tokio::sync::Mutex::new(Tokens {
                refresh: refresh_token.into(),
                access: None,
                good_until: Instant::now(),
            }),
        }
    }

    /// An access token that works now, trading the refresh token for a new one when
    /// needed. A new refresh token is kept before it is used.
    async fn access_token(&self, force: bool) -> Result<String, Error> {
        let mut tokens = self.tokens.lock().await;
        if !force
            && let Some(access) = &tokens.access
            && Instant::now() < tokens.good_until
        {
            return Ok(access.clone());
        }
        let body = form_body(&[
            ("client_id", CLIENT_ID),
            ("grant_type", "refresh_token"),
            ("refresh_token", &tokens.refresh),
        ]);
        let mut throttles = 0;
        let response = loop {
            let sent = self
                .http
                .post(&self.token_url)
                .header(
                    reqwest::header::CONTENT_TYPE,
                    "application/x-www-form-urlencoded",
                )
                .body(body.clone())
                .send()
                .await;
            let response = sent.map_err(|_| Error::Unreachable)?;
            let status = response.status();
            if (status == StatusCode::TOO_MANY_REQUESTS
                || status == StatusCode::SERVICE_UNAVAILABLE)
                && throttles < 4
            {
                let wait = retry_after(response.headers()).unwrap_or(1);
                tokio::time::sleep(Duration::from_secs(wait.min(300))).await;
                throttles += 1;
                continue;
            }
            break response;
        };
        let status = response.status();
        if !status.is_success() {
            return Err(if status.is_server_error() {
                Error::Unreachable
            } else {
                Error::Refused
            });
        }
        let document: serde_json::Value = response
            .json()
            .await
            .map_err(|_| Error::Other("Microsoft's token answer could not be read".to_string()))?;
        let access = document
            .get("access_token")
            .and_then(|value| value.as_str())
            .filter(|token| !token.is_empty())
            .ok_or_else(|| {
                Error::Other("Microsoft's token answer held no access token".to_string())
            })?
            .to_string();
        if let Some(refresh) = document
            .get("refresh_token")
            .and_then(|value| value.as_str())
            .filter(|token| !token.is_empty())
        {
            (self.keep)(refresh);
            tokens.refresh = refresh.to_string();
        }
        let expires_in = document
            .get("expires_in")
            .and_then(|value| value.as_u64())
            .unwrap_or(3600);
        let margin = 60.min(expires_in / 2);
        tokens.good_until = Instant::now() + Duration::from_secs(expires_in.saturating_sub(margin));
        tokens.access = Some(access.clone());
        Ok(access)
    }

    /// Sends one request to Graph with the sign-in on it, renewing the token once when
    /// Microsoft says it is no longer good and waiting out a slow-down.
    async fn graph(
        &self,
        method: Method,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&serde_json::Value>,
    ) -> Result<reqwest::Response, Error> {
        let mut refreshed = false;
        let mut throttles = 0;
        loop {
            let token = self.access_token(refreshed).await?;
            let mut request = self.http.request(method.clone(), url).bearer_auth(&token);
            for (name, value) in headers {
                request = request.header(*name, *value);
            }
            if let Some(body) = body {
                request = request.json(body);
            }
            let response = request.send().await.map_err(|_| Error::Unreachable)?;
            let status = response.status();
            if status == StatusCode::UNAUTHORIZED && !refreshed {
                refreshed = true;
                continue;
            }
            if (status == StatusCode::TOO_MANY_REQUESTS
                || status == StatusCode::SERVICE_UNAVAILABLE)
                && throttles < 4
            {
                let wait = retry_after(response.headers()).unwrap_or(1);
                tokio::time::sleep(Duration::from_secs(wait.min(300))).await;
                throttles += 1;
                continue;
            }
            if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
                return Err(Error::Refused);
            }
            if status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
                return Err(Error::Unreachable);
            }
            return Ok(response);
        }
    }

    /// Checks that the sign-in works now.
    pub async fn verify(&self) -> Result<(), Error> {
        let url = format!("{}/me?$select=id", self.graph);
        let response = self.graph(Method::GET, &url, &[], None).await?;
        if response.status().is_success() {
            Ok(())
        } else {
            Err(answer_error(response.status()))
        }
    }

    /// Waits until something in the mailbox may have changed, looking about once a minute.
    pub async fn wait_for_change(&self, at_most: Duration) -> Result<(), Error> {
        tokio::time::sleep(at_most.min(LOOK_EVERY)).await;
        Ok(())
    }

    /// Moves emails with these provider ids to Deleted Items.
    pub async fn move_to_trash(&self, ids: &[String]) -> Result<(), Error> {
        if ids.is_empty() {
            return Ok(());
        }
        let url = format!("{}/me/mailFolders/deleteditems?$select=id", self.graph);
        let response = self
            .graph(Method::GET, &url, &[("Prefer", PREFER_ID)], None)
            .await?;
        if !response.status().is_success() {
            return Err(answer_error(response.status()));
        }
        let folder: serde_json::Value = response.json().await.map_err(|_| bad_answer())?;
        let destination = folder
            .get("id")
            .and_then(|value| value.as_str())
            .filter(|id| !id.is_empty())
            .ok_or_else(|| {
                Error::Other("Microsoft Graph named no deleted items folder".to_string())
            })?
            .to_string();
        for id in ids {
            let url = self.message_url(id, "/move");
            let body = json!({ "destinationId": destination });
            let response = self
                .graph(Method::POST, &url, &[("Prefer", PREFER_ID)], Some(&body))
                .await?;
            let status = response.status();
            if status.is_success() || status == StatusCode::NOT_FOUND {
                continue;
            }
            return Err(answer_error(status));
        }
        Ok(())
    }

    /// Marks emails with these provider ids read or unread.
    pub async fn set_read(&self, ids: &[String], read: bool) -> Result<(), Error> {
        for id in ids {
            let url = self.message_url(id, "");
            let body = json!({ "isRead": read });
            let response = self
                .graph(Method::PATCH, &url, &[("Prefer", PREFER_ID)], Some(&body))
                .await?;
            let status = response.status();
            if status.is_success() || status == StatusCode::NOT_FOUND {
                continue;
            }
            return Err(answer_error(status));
        }
        Ok(())
    }

    /// Fetches the bytes of one attachment, from what its fetch place names.
    pub async fn attachment_bytes(&self, fetch: &crate::Place) -> Result<Vec<u8>, Error> {
        let place: AttachmentPlace = serde_json::from_value(fetch.0.clone())
            .map_err(|_| Error::Other("the attachment place could not be read".to_string()))?;
        let url = format!(
            "{}/me/messages/{}/attachments/{}/$value",
            self.graph,
            encode_segment(&place.message),
            encode_segment(&place.attachment)
        );
        let response = self
            .graph(Method::GET, &url, &[("Prefer", PREFER_ID)], None)
            .await?;
        if response.status().is_success() {
            return response
                .bytes()
                .await
                .map(|bytes| bytes.to_vec())
                .map_err(|_| Error::Unreachable);
        }
        if response.status() == StatusCode::NOT_FOUND {
            return Err(Error::Other(
                "the attachment is no longer there".to_string(),
            ));
        }
        let url = format!(
            "{}/me/messages/{}/attachments/{}",
            self.graph,
            encode_segment(&place.message),
            encode_segment(&place.attachment)
        );
        let response = self
            .graph(Method::GET, &url, &[("Prefer", PREFER_ID)], None)
            .await?;
        if !response.status().is_success() {
            return Err(answer_error(response.status()));
        }
        let document: serde_json::Value = response.json().await.map_err(|_| bad_answer())?;
        let encoded = document
            .get("contentBytes")
            .and_then(|value| value.as_str())
            .ok_or_else(|| Error::Other("the attachment held no bytes".to_string()))?;
        STANDARD
            .decode(encoded)
            .map_err(|_| Error::Other("the attachment's bytes could not be read".to_string()))
    }

    /// The Graph address of a message, with an optional tail such as `/move`.
    fn message_url(&self, id: &str, tail: &str) -> String {
        format!("{}/me/messages/{}{}", self.graph, encode_segment(id), tail)
    }
}

/// The query pair encoding of a form body.
fn form_body(pairs: &[(&str, &str)]) -> String {
    let mut url = reqwest::Url::parse("http://localhost/").expect("a fixed address parses");
    url.query_pairs_mut().extend_pairs(pairs);
    url.query().unwrap_or("").to_string()
}

/// Seconds Microsoft asks Blank to wait, when it says so.
fn retry_after(headers: &reqwest::header::HeaderMap) -> Option<u64> {
    headers
        .get(reqwest::header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// Why Microsoft's answer did not work.
fn answer_error(status: StatusCode) -> Error {
    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Error::Refused,
        _ => Error::Other(format!("Microsoft Graph answered {status}")),
    }
}

/// An answer that did not have the shape Blank expects.
fn bad_answer() -> Error {
    Error::Other("Microsoft Graph gave an answer Blank could not read".to_string())
}

/// Encodes one part of a path, so an id that holds a slash or a question mark stays one part.
fn encode_segment(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}
