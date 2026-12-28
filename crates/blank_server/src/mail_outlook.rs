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

/// How long one sign-in attempt waits for the browser to come back.
const ATTEMPT_LIFE: Duration = Duration::from_secs(600);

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
