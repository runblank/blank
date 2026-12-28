//! Connecting an Outlook mailbox through Microsoft's sign-in.

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use blank_mail::outlook::{CLIENT_ID, SCOPE};
use blank_protocol::MailConnectFailure;
use rand::{RngExt, distr::Alphanumeric};
use sha2::{Digest, Sha256};

/// Where Microsoft sends the browser to sign in.
const AUTHORIZE: &str = "https://login.microsoftonline.com/common/oauth2/v2.0/authorize";

/// Where a sign-in code is traded for tokens.
const TOKEN: &str = "https://login.microsoftonline.com/common/oauth2/v2.0/token";

/// Where Microsoft Graph is reached.
const GRAPH: &str = "https://graph.microsoft.com/v1.0";

/// How long one request to Microsoft may take.
const REQUEST_WAIT: Duration = Duration::from_secs(15);

/// How long one sign-in attempt waits for the browser to come back.
const ATTEMPT_LIFE: Duration = Duration::from_secs(600);

/// The mailbox address and refresh token Microsoft sign-in gave. It has no `Debug`, so that
/// the refresh token is never printed by accident.
pub struct Connected {
    pub address: String,
    pub refresh: String,
}

/// One sign-in attempt that waits for the browser to come back. It has no `Debug`, so that
/// its secrets are never printed by accident.
struct Attempt {
    verifier: String,
    state: String,
    redirect: String,
    expires_at: Instant,
}

/// The attempts that wait, one person at a time.
static PENDING: LazyLock<Mutex<HashMap<String, Attempt>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Where Microsoft's sign-in and Graph live.
struct Microsoft {
    client_id: String,
    authorize: String,
    token: String,
    graph: String,
}

impl Microsoft {
    /// Microsoft's own addresses and Blank's app id.
    fn live() -> Microsoft {
        Microsoft {
            client_id: CLIENT_ID.to_string(),
            authorize: AUTHORIZE.to_string(),
            token: TOKEN.to_string(),
            graph: GRAPH.to_string(),
        }
    }
}

/// Begins connecting `login`'s Outlook mailbox, answering the address for the browser.
pub async fn begin(login: &str, redirect: &str) -> Result<String, MailConnectFailure> {
    begin_with(&Microsoft::live(), login, redirect).await
}

/// Trades the state and code the browser came back with for the mailbox's address and
/// refresh token.
pub async fn finish(login: &str, state: &str, code: &str) -> Result<Connected, MailConnectFailure> {
    finish_with(&Microsoft::live(), login, state, code).await
}

async fn begin_with(
    microsoft: &Microsoft,
    login: &str,
    redirect: &str,
) -> Result<String, MailConnectFailure> {
    if login.is_empty() || microsoft.client_id.trim().is_empty() {
        return Err(MailConnectFailure::Other);
    }
    if !is_loopback_redirect(redirect) {
        return Err(MailConnectFailure::Other);
    }
    let verifier = random_text(64);
    let state = random_text(48);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let mut url =
        reqwest::Url::parse(&microsoft.authorize).map_err(|_| MailConnectFailure::Other)?;
    url.query_pairs_mut()
        .append_pair("client_id", &microsoft.client_id)
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", redirect)
        .append_pair("response_mode", "query")
        .append_pair("scope", SCOPE)
        .append_pair("state", &state)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256");
    let now = Instant::now();
    let mut pending = PENDING.lock().map_err(|_| MailConnectFailure::Other)?;
    pending.retain(|_, attempt| attempt.expires_at > now);
    pending.insert(
        login.to_string(),
        Attempt {
            verifier,
            state,
            redirect: redirect.to_string(),
            expires_at: now + ATTEMPT_LIFE,
        },
    );
    Ok(url.to_string())
}

async fn finish_with(
    microsoft: &Microsoft,
    login: &str,
    state: &str,
    code: &str,
) -> Result<Connected, MailConnectFailure> {
    if microsoft.client_id.trim().is_empty() {
        return Err(MailConnectFailure::Other);
    }
    let now = Instant::now();
    let attempt = {
        let mut pending = PENDING.lock().map_err(|_| MailConnectFailure::Other)?;
        let Some(attempt) = pending.remove(login) else {
            return Err(MailConnectFailure::Other);
        };
        if attempt.expires_at <= now {
            return Err(MailConnectFailure::Other);
        }
        attempt
    };
    if !crate::shared::same(state.as_bytes(), attempt.state.as_bytes()) {
        return Err(MailConnectFailure::Other);
    }
    if code.trim().is_empty() {
        return Err(MailConnectFailure::Other);
    }
    let http = reqwest::Client::builder()
        .timeout(REQUEST_WAIT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| MailConnectFailure::Other)?;
    let response = post_form(
        &http,
        &microsoft.token,
        &[
            ("client_id", microsoft.client_id.as_str()),
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", attempt.redirect.as_str()),
            ("code_verifier", attempt.verifier.as_str()),
        ],
    )
    .await?;
    let status = response.status();
    if !status.is_success() {
        return Err(if status.is_server_error() {
            MailConnectFailure::Other
        } else {
            MailConnectFailure::Refused
        });
    }
    let tokens: serde_json::Value = response
        .json()
        .await
        .map_err(|_| MailConnectFailure::Other)?;
    let access = tokens
        .get("access_token")
        .and_then(|value| value.as_str())
        .filter(|token| !token.is_empty())
        .ok_or(MailConnectFailure::Other)?
        .to_string();
    let refresh = tokens
        .get("refresh_token")
        .and_then(|value| value.as_str())
        .filter(|token| !token.is_empty())
        .ok_or(MailConnectFailure::Other)?
        .to_string();
    let address = profile_address(&http, microsoft, &access).await?;
    Ok(Connected { address, refresh })
}

/// Reads the mailbox's address from Microsoft Graph with a fresh access token.
async fn profile_address(
    http: &reqwest::Client,
    microsoft: &Microsoft,
    access: &str,
) -> Result<String, MailConnectFailure> {
    let url = format!(
        "{}/me?{}",
        microsoft.graph.trim_end_matches('/'),
        query_pairs(&[("$select", "mail,userPrincipalName")])
    );
    let mut throttles = 0;
    let response = loop {
        let sent = http.get(&url).bearer_auth(access).send().await;
        let response = sent.map_err(|_| MailConnectFailure::NotReached)?;
        let status = response.status();
        if is_slow_down(status) && throttles < 4 {
            let wait = retry_after(response.headers()).unwrap_or(1);
            tokio::time::sleep(Duration::from_secs(wait.min(300))).await;
            throttles += 1;
            continue;
        }
        break response;
    };
    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Err(MailConnectFailure::Refused);
    }
    if !status.is_success() {
        return Err(MailConnectFailure::Other);
    }
    let document: serde_json::Value = response
        .json()
        .await
        .map_err(|_| MailConnectFailure::Other)?;
    let field = |name: &str| {
        document
            .get(name)
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    field("mail")
        .or_else(|| field("userPrincipalName"))
        .ok_or(MailConnectFailure::Other)
}

/// Sends one form-encoded request and waits out a slow-down.
async fn post_form(
    http: &reqwest::Client,
    address: &str,
    pairs: &[(&str, &str)],
) -> Result<reqwest::Response, MailConnectFailure> {
    let body = query_pairs(pairs);
    let mut throttles = 0;
    loop {
        let sent = http
            .post(address)
            .header(
                reqwest::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .body(body.clone())
            .send()
            .await;
        let response = sent.map_err(|_| MailConnectFailure::NotReached)?;
        let status = response.status();
        if is_slow_down(status) && throttles < 4 {
            let wait = retry_after(response.headers()).unwrap_or(1);
            tokio::time::sleep(Duration::from_secs(wait.min(300))).await;
            throttles += 1;
            continue;
        }
        return Ok(response);
    }
}

/// Whether the browser may come back to this address: an HTTP address on this computer.
fn is_loopback_redirect(redirect: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(redirect) else {
        return false;
    };
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_none()
    {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.parse::<std::net::IpAddr>()
        .is_ok_and(|address| address.is_loopback())
}

/// A fresh secret of `length` letters and digits from the system's random source.
fn random_text(length: usize) -> String {
    rand::rng()
        .sample_iter(&Alphanumeric)
        .take(length)
        .map(char::from)
        .collect()
}

/// The query pair encoding of a form body.
fn query_pairs(pairs: &[(&str, &str)]) -> String {
    let mut url = reqwest::Url::parse("http://localhost/").expect("a fixed address parses");
    url.query_pairs_mut().extend_pairs(pairs);
    url.query().unwrap_or("").to_string()
}

fn is_slow_down(status: reqwest::StatusCode) -> bool {
    status == reqwest::StatusCode::TOO_MANY_REQUESTS
        || status == reqwest::StatusCode::SERVICE_UNAVAILABLE
}

fn retry_after(headers: &reqwest::header::HeaderMap) -> Option<u64> {
    headers
        .get(reqwest::header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse()
        .ok()
}
