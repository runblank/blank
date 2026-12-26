//! Talking to the sign-in service over HTTPS, or plain HTTP to a stand-in on this computer.

use std::{sync::Arc, time::Duration};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use blank_protocol::SignInFailure;
use rand::{RngExt, distr::Alphanumeric};
use sha2::{Digest, Sha256};
use tokio::sync::Mutex;

/// How long one request to the service may take.
pub(crate) const REQUEST_WAIT: Duration = Duration::from_secs(10);

/// The scope Blank asks the service for.
const SCOPE: &str = "openid profile email offline_access";

/// Why work with the service did not get through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Broken {
    /// The service could not be reached.
    Unreachable,
    /// The service answered, and refused.
    Refused,
    /// The service said the code or the refresh token is no good.
    InvalidGrant,
}

impl Broken {
    /// The failure a sign-in attempt reports for this.
    pub fn failure(self) -> SignInFailure {
        match self {
            Broken::Unreachable => SignInFailure::Unreachable,
            Broken::Refused | Broken::InvalidGrant => SignInFailure::Refused,
        }
    }
}

/// One sign-in attempt: where the browser goes, and the secrets to remember until it
/// comes back. It has no `Debug`, so that the secrets are never printed by accident.
pub struct Started {
    /// The browser's sign-in address.
    pub url: String,
    /// The PKCE verifier the token trade needs.
    pub verifier: String,
    /// The state the callback must bring back.
    pub state: String,
}

/// The tokens the service gives for a code. It has no `Debug`, so that they are never
/// printed by accident.
pub struct Tokens {
    /// The token that asks who signed in.
    pub access: String,
    /// The token that keeps the person signed in.
    pub refresh: String,
}

/// What the service gives when a refresh token is traded for a new access token. It has no
/// `Debug`, so that its tokens are never printed by accident.
pub struct Renewal {
    /// The fresh token that asks who signed in.
    pub access: String,
    /// The new refresh token, when the service gives one.
    pub refresh: Option<String>,
    /// How many seconds the access token is good for, when the service says.
    pub expires_in: Option<u64>,
}

/// A Blank account, as the sign-in service names it. It has no `Debug`, so that the email
/// and name are never printed by accident.
#[derive(Clone, PartialEq, Eq)]
pub struct Account {
    /// The account's id as the sign-in service gives it, such as `user_...`.
    pub id: String,
    /// The account's email address, when known.
    pub email: Option<String>,
    /// The account's name, when known.
    pub name: Option<String>,
}

/// What the service's settings document says that Blank uses.
struct Settings {
    /// Where the browser signs in.
    authorization: String,
    /// Where a code is traded for tokens.
    token: String,
    /// Who an access token belongs to.
    userinfo: String,
    /// Where a refresh token is revoked, when the service names a safe address.
    revoke: Option<String>,
}

/// The client for one sign-in service.
pub struct Service {
    issuer: String,
    client: String,
    http: Option<reqwest::Client>,
    /// The service's settings, read once and kept for the server's life.
    settings: Mutex<Option<Arc<Settings>>>,
}

impl Service {
    /// A client for the service at `issuer`, as the app `client`.
    pub fn new(issuer: String, client: String) -> Service {
        let http = reqwest::Client::builder()
            .timeout(REQUEST_WAIT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .ok();
        Service {
            issuer,
            client,
            http,
            settings: Mutex::new(None),
        }
    }

    /// Begins an attempt that returns to `redirect`: makes fresh attempt secrets and
    /// answers the browser's address with what to remember until it comes back.
    pub async fn begin(&self, redirect: &str) -> Result<Started, Broken> {
        let settings = self.settings().await?;
        let verifier = random_text(64);
        let state = random_text(48);
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let mut url = reqwest::Url::parse(&settings.authorization).map_err(|_| Broken::Refused)?;
        url.query_pairs_mut()
            .append_pair("client_id", &self.client)
            .append_pair("response_type", "code")
            .append_pair("redirect_uri", redirect)
            .append_pair("scope", SCOPE)
            .append_pair("state", &state)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256");
        Ok(Started {
            url: url.to_string(),
            verifier,
            state,
        })
    }

    /// Trades `code` at the token endpoint, as the attempt that returns to `redirect` and
    /// holds `verifier`, and answers its tokens.
    pub async fn trade_code(
        &self,
        code: &str,
        redirect: &str,
        verifier: &str,
    ) -> Result<Tokens, Broken> {
        let settings = self.settings().await?;
        let answer = self
            .post_form(
                &settings.token,
                &[
                    ("grant_type", "authorization_code"),
                    ("code", code),
                    ("redirect_uri", redirect),
                    ("client_id", &self.client),
                    ("code_verifier", verifier),
                ],
            )
            .await?;
        Ok(Tokens {
            access: text_field(&answer, "access_token")?,
            refresh: text_field(&answer, "refresh_token")?,
        })
    }

    /// Trades `refresh_token` for a new access token and any new refresh token the service
    /// gives.
    pub async fn refresh(&self, refresh_token: &str) -> Result<Renewal, Broken> {
        let settings = self.settings().await?;
        let answer = self
            .post_form(
                &settings.token,
                &[
                    ("grant_type", "refresh_token"),
                    ("refresh_token", refresh_token),
                    ("client_id", &self.client),
                ],
            )
            .await?;
        Ok(Renewal {
            access: text_field(&answer, "access_token")?,
            refresh: answer
                .get("refresh_token")
                .and_then(|value| value.as_str())
                .filter(|token| !token.is_empty())
                .map(str::to_string),
            expires_in: answer.get("expires_in").and_then(|value| value.as_u64()),
        })
    }

    /// Tells the service that `refresh_token` is no longer wanted.
    pub async fn revoke(&self, refresh_token: &str) -> Result<(), Broken> {
        let settings = self.settings().await?;
        let Some(address) = &settings.revoke else {
            return Ok(());
        };
        let http = self.http.as_ref().ok_or(Broken::Unreachable)?;
        if !allowed(address) {
            return Err(Broken::Refused);
        }
        let mut form = reqwest::Url::parse("http://localhost/").map_err(|_| Broken::Refused)?;
        form.query_pairs_mut().extend_pairs([
            ("token", refresh_token),
            ("token_type_hint", "refresh_token"),
            ("client_id", self.client.as_str()),
        ]);
        let answer = http
            .post(address)
            .header(
                reqwest::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .body(form.query().unwrap_or("").to_string())
            .send()
            .await
            .map_err(|_| Broken::Unreachable)?;
        if answer.status().is_success() {
            Ok(())
        } else {
            Err(Broken::Refused)
        }
    }

    /// Asks the service who `access` belongs to.
    pub async fn userinfo(&self, access: &str) -> Result<Account, Broken> {
        let settings = self.settings().await?;
        let http = self.http.as_ref().ok_or(Broken::Unreachable)?;
        if !allowed(&settings.userinfo) {
            return Err(Broken::Refused);
        }
        let answer = http
            .get(&settings.userinfo)
            .bearer_auth(access)
            .send()
            .await
            .map_err(|_| Broken::Unreachable)?;
        if !answer.status().is_success() {
            return Err(Broken::Refused);
        }
        let document: serde_json::Value = answer.json().await.map_err(|_| Broken::Refused)?;
        let id = text_field(&document, "sub")?;
        let optional = |name: &str| {
            document
                .get(name)
                .and_then(|value| value.as_str())
                .filter(|text| !text.is_empty())
                .map(str::to_string)
        };
        Ok(Account {
            id,
            email: optional("email"),
            name: optional("name"),
        })
    }

    /// Sends one form-encoded request to `address` and answers its JSON body.
    async fn post_form(
        &self,
        address: &str,
        pairs: &[(&str, &str)],
    ) -> Result<serde_json::Value, Broken> {
        let http = self.http.as_ref().ok_or(Broken::Unreachable)?;
        if !allowed(address) {
            return Err(Broken::Refused);
        }
        let mut form = reqwest::Url::parse("http://localhost/").map_err(|_| Broken::Refused)?;
        form.query_pairs_mut().extend_pairs(pairs);
        let answer = http
            .post(address)
            .header(
                reqwest::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .body(form.query().unwrap_or("").to_string())
            .send()
            .await
            .map_err(|_| Broken::Unreachable)?;
        if !answer.status().is_success() {
            let document: Option<serde_json::Value> = answer.json().await.ok();
            let refused = document
                .as_ref()
                .and_then(|document| document.get("error"))
                .and_then(|error| error.as_str());
            return Err(if refused == Some("invalid_grant") {
                Broken::InvalidGrant
            } else {
                Broken::Refused
            });
        }
        answer.json().await.map_err(|_| Broken::Refused)
    }

    /// The service's settings document, read once and kept for the server's life.
    async fn settings(&self) -> Result<Arc<Settings>, Broken> {
        if let Some(settings) = self.settings.lock().await.clone() {
            return Ok(settings);
        }
        let origin = origin_of(&self.issuer).ok_or(Broken::Refused)?;
        let address = format!(
            "{}/.well-known/openid-configuration",
            self.issuer.trim_end_matches('/')
        );
        let http = self.http.as_ref().ok_or(Broken::Unreachable)?;
        if !allowed(&address) {
            return Err(Broken::Refused);
        }
        let answer = http
            .get(&address)
            .send()
            .await
            .map_err(|_| Broken::Unreachable)?;
        if !answer.status().is_success() {
            return Err(Broken::Refused);
        }
        let document: serde_json::Value = answer.json().await.map_err(|_| Broken::Refused)?;
        let address = |name: &str| {
            document
                .get(name)
                .and_then(|value| value.as_str())
                .filter(|address| allowed(address) && on_origin(address, &origin))
                .map(str::to_string)
                .ok_or(Broken::Refused)
        };
        let revoke = document
            .get("revocation_endpoint")
            .and_then(|value| value.as_str())
            .filter(|address| allowed(address) && on_origin(address, &origin))
            .map(str::to_string);
        let settings = Arc::new(Settings {
            authorization: address("authorization_endpoint")?,
            token: address("token_endpoint")?,
            userinfo: address("userinfo_endpoint")?,
            revoke,
        });
        *self.settings.lock().await = Some(settings.clone());
        Ok(settings)
    }
}

/// A non-empty text field of a JSON document.
fn text_field(document: &serde_json::Value, name: &str) -> Result<String, Broken> {
    document
        .get(name)
        .and_then(|value| value.as_str())
        .filter(|text| !text.is_empty())
        .map(str::to_string)
        .ok_or(Broken::Refused)
}

/// Whether an address may be spoken to: HTTPS, or plain HTTP to a stand-in on this
/// computer.
pub(crate) fn allowed(address: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(address) else {
        return false;
    };
    match url.scheme() {
        "https" => url.username().is_empty() && url.password().is_none(),
        "http" => {
            url.host_str() == Some("127.0.0.1")
                && url.port().is_some()
                && url.username().is_empty()
                && url.password().is_none()
        }
        _ => false,
    }
}

/// The issuer's own origin, when it is an address Blank may speak to.
fn origin_of(issuer: &str) -> Option<String> {
    if !allowed(issuer) {
        return None;
    }
    let url = reqwest::Url::parse(issuer).ok()?;
    Some(url.origin().ascii_serialization())
}

/// Whether `address` belongs to the origin, and not to another host or scheme.
fn on_origin(address: &str, origin: &str) -> bool {
    reqwest::Url::parse(address).is_ok_and(|url| url.origin().ascii_serialization() == origin)
}

/// A fresh secret of `length` letters and digits from the system's random source.
fn random_text(length: usize) -> String {
    rand::rng()
        .sample_iter(&Alphanumeric)
        .take(length)
        .map(char::from)
        .collect()
}
