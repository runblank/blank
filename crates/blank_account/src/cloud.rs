//! Talking to Blank's Cloud service over HTTPS, or plain HTTP to a stand-in here.

use crate::{
    kept::{AccessError, KeptAccount},
    service::{REQUEST_WAIT, Service, allowed},
};
use serde::{Deserialize, Serialize};

/// The Cloud service's address when `BLANK_CLOUD_URL` names none.
pub const CLOUD_ADDRESS: &str = "https://cloud.runblank.com";

/// Why work with the Cloud service did not get through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloudError {
    /// The service could not be reached.
    Unreachable,
    /// The access token is no good: sign in again.
    SignInAgain,
    /// There is no workspace for this account, or it is not in it.
    NoWorkspace,
    /// The subscription is over.
    Closed,
    /// The machine is not ready yet; wait this many seconds.
    Starting { retry_after: u64 },
    /// Asked too often; wait this many seconds.
    SlowDown { retry_after: u64 },
    /// Anything else, including an answer that does not have the promised shape.
    Other,
}

/// Why a call of the Cloud service about people, seats, bills or a copy did not get
/// through. It mirrors [`CloudError`] and adds what those calls tell apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallError {
    /// The service could not be reached.
    Unreachable,
    /// The access token is no good: sign in again.
    SignInAgain,
    /// There is no workspace for this account, or it is not in it.
    NoWorkspace,
    /// The subscription is over.
    Closed,
    /// The machine is not ready yet; wait this many seconds.
    Starting { retry_after: u64 },
    /// Asked too often; wait this many seconds.
    SlowDown { retry_after: u64 },
    /// Every seat is taken.
    NoSeat,
    /// The email address is not one Blank can invite.
    BadEmail,
    /// This account already has a workspace that is not closed.
    Already,
    /// The card was refused; nothing changed.
    Card,
    /// More seats are in use than were asked for.
    SeatsInUse,
    /// The owner has cancelled the plan.
    Ends,
    /// Nobody pays for this workspace through Polar.
    NoSubscription,
    /// There is no copy to fetch.
    NoCopy,
    /// Only the owner may do this.
    NotYours,
    /// Anything else, including an answer that does not have the promised shape.
    Other,
}

/// What the prices are, in cents a month.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prices {
    /// Whether the app offers an upgrade.
    pub open: bool,
    /// The currency of the amounts, such as `usd`.
    pub currency: String,
    /// The base price of a month.
    pub base: u64,
    /// The price of one more seat a month.
    pub seat: u64,
    /// How many seats are included in the base price.
    pub included: u64,
}

/// One workspace as this account sees it in answer to `/v1/me`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workspace {
    /// The workspace's id.
    pub id: String,
    /// Where opening the workspace stands.
    pub state: WorkspaceState,
    /// What this account may do in the workspace.
    pub role: Role,
}

/// Where a workspace stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceState {
    Starting,
    Ready,
    Closed,
}

/// What an account may do in a workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Admin,
    Member,
}

/// What `/v1/me` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Me {
    /// The workspace this account is in, or `None` when there is none.
    pub workspace: Option<Workspace>,
}

/// What `/v1/pass` answers: where to connect and how to be let in. It has no `Debug` that
/// prints the pass or cookie, so they are never printed by accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pass {
    /// The workspace's id.
    pub workspace: String,
    /// The address of the machine that runs the workspace.
    pub address: String,
    /// The cookie the machine's host asks for, when it asks for one.
    pub cookie: Option<String>,
    /// The pass that lets the app in.
    pub pass: String,
    /// When the pass ends, in seconds since 1970.
    pub ends: u64,
}

/// The people with a seat in a workspace and how many seats it has.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct People {
    /// How many seats the plan has.
    pub seats: u64,
    /// Everybody with a seat, the owner first.
    pub people: Vec<Person>,
}

/// One person with a seat in a workspace.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    /// The person's id with the service.
    pub id: String,
    /// The person's email address.
    pub email: String,
    /// The person's name, when known.
    #[serde(default)]
    pub name: Option<String>,
    /// Where this person stands.
    pub state: PersonState,
}

/// Where a person with a seat stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PersonState {
    /// The owner of the business.
    Owner,
    /// Invited, and not here yet.
    Invited,
    /// Signed in and here.
    Here,
}

/// What adding a person answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddedPerson {
    /// The person who now has a seat, or already had one.
    pub person: Person,
}

/// The page a person pays on to start a workspace.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkout {
    /// The page to open in the person's browser.
    pub url: String,
}

/// What the plan is and when the next payment is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    /// How many seats the plan has now.
    pub seats: u64,
    /// How many seats begin with the next payment, when fewer than now.
    #[serde(default)]
    pub next_seats: Option<u64>,
    /// How many seats the owner, everybody invited and everybody here use.
    pub used: u64,
    /// What the next payment is, in cents, before tax.
    pub month: u64,
    /// The currency of the amounts, such as `usd`.
    pub currency: String,
    /// When the next payment is due, when there is one.
    #[serde(default)]
    pub next_payment: Option<String>,
    /// Whether the owner has cancelled, so Cloud ends on `next_payment`.
    pub ends: bool,
}

/// The page with the card, the bills and the cancel button.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Billing {
    /// The page to open in the person's browser.
    pub url: String,
}

/// The newest copy of a whole business.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopyFile {
    /// Where to fetch the copy from, good for one hour. Never logged.
    pub url: String,
    /// How many bytes the copy is.
    pub bytes: u64,
    /// When the copy was made.
    pub made_at: String,
}

impl std::fmt::Debug for Pass {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pass")
            .field("workspace", &self.workspace)
            .field("address", &self.address)
            .field("cookie", &self.cookie.as_ref().map(|_| "<hidden>"))
            .field("pass", &"<hidden>")
            .field("ends", &self.ends)
            .finish()
    }
}

impl Default for Cloud {
    fn default() -> Cloud {
        Cloud::new()
    }
}

/// The client for Blank's Cloud service. Cheap to clone, and cheap to call again.
#[derive(Clone)]
pub struct Cloud {
    address: String,
    http: Option<reqwest::Client>,
}

impl Cloud {
    /// A client for `BLANK_CLOUD_URL`, or the Cloud service when it names none.
    pub fn new() -> Cloud {
        let address = std::env::var("BLANK_CLOUD_URL")
            .ok()
            .filter(|address| !address.is_empty())
            .unwrap_or_else(|| CLOUD_ADDRESS.to_string());
        Cloud::at(address)
    }

    /// A client for the Cloud service at `address`.
    pub fn at(address: impl Into<String>) -> Cloud {
        let http = reqwest::Client::builder()
            .timeout(REQUEST_WAIT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .ok();
        Cloud {
            address: address.into(),
            http,
        }
    }
    /// The prices the app shows.
    pub async fn prices(&self) -> Result<Prices, CloudError> {
        let address = self.url("/v1/prices")?;
        let response = self
            .http()?
            .get(address)
            .send()
            .await
            .map_err(|_| CloudError::Unreachable)?;
        read(response).await
    }

    /// The workspace this account is in, if one.
    pub async fn me(&self, access: &str) -> Result<Me, CloudError> {
        let address = self.url("/v1/me")?;
        let response = self
            .http()?
            .get(address)
            .bearer_auth(access)
            .send()
            .await
            .map_err(|_| CloudError::Unreachable)?;
        read(response).await
    }

    /// The workspace this account is in, using the kept account's access token and renewing
    /// once when the service refuses it with 401.
    pub async fn me_kept(&self, kept: &KeptAccount, service: &Service) -> Result<Me, CloudError> {
        let access = kept.access_token(service).await.map_err(access_error)?;
        match self.me(&access).await {
            Err(CloudError::SignInAgain) => {
                let access = kept.renew_access(service).await.map_err(access_error)?;
                self.me(&access).await
            }
            other => other,
        }
    }

    /// Asks for a pass to `workspace`, using the kept account's access token and renewing
    /// once when the service refuses it with 401.
    pub async fn pass_kept(
        &self,
        kept: &KeptAccount,
        service: &Service,
        workspace: &str,
    ) -> Result<Pass, CloudError> {
        let access = kept.access_token(service).await.map_err(access_error)?;
        match self.pass(&access, workspace).await {
            Err(CloudError::SignInAgain) => {
                let access = kept.renew_access(service).await.map_err(access_error)?;
                self.pass(&access, workspace).await
            }
            other => other,
        }
    }

    /// Asks for a pass to `workspace` for this account.
    pub async fn pass(&self, access: &str, workspace: &str) -> Result<Pass, CloudError> {
        #[derive(Serialize)]
        struct Ask<'a> {
            workspace: &'a str,
        }
        let address = self.url("/v1/pass")?;
        let response = self
            .http()?
            .post(address)
            .bearer_auth(access)
            .json(&Ask { workspace })
            .send()
            .await
            .map_err(|_| CloudError::Unreachable)?;
        read(response).await
    }

    /// The people with a seat in this account's workspace, using the access token.
    pub async fn people(&self, access: &str) -> Result<People, CallError> {
        let response = self
            .builder(reqwest::Method::GET, "/v1/people", Some(access))?
            .send()
            .await
            .map_err(|_| CallError::Unreachable)?;
        read_call(response).await
    }

    /// The people with a seat in this account's workspace, renewing the kept account's
    /// access token once when the service refuses it with 401.
    pub async fn people_kept(
        &self,
        kept: &KeptAccount,
        service: &Service,
    ) -> Result<People, CallError> {
        kept_answer(
            kept,
            service,
            |access| async move { self.people(&access).await },
        )
        .await
    }

    /// Invites `email` to a seat in this account's workspace.
    pub async fn add_person(&self, access: &str, email: &str) -> Result<AddedPerson, CallError> {
        #[derive(Serialize)]
        struct Ask<'a> {
            email: &'a str,
        }
        let response = self
            .builder(reqwest::Method::POST, "/v1/people", Some(access))?
            .json(&Ask { email })
            .send()
            .await
            .map_err(|_| CallError::Unreachable)?;
        read_call(response).await
    }

    /// Invites `email` to a seat, renewing the kept account's access token once on 401.
    pub async fn add_person_kept(
        &self,
        kept: &KeptAccount,
        service: &Service,
        email: &str,
    ) -> Result<AddedPerson, CallError> {
        kept_answer(kept, service, |access| async move {
            self.add_person(&access, email).await
        })
        .await
    }

    /// Takes the person `id` off this account's workspace.
    pub async fn remove_person(&self, access: &str, id: &str) -> Result<(), CallError> {
        let path = format!("/v1/people/{id}");
        let response = self
            .builder(reqwest::Method::DELETE, &path, Some(access))?
            .send()
            .await
            .map_err(|_| CallError::Unreachable)?;
        let _: serde_json::Value = read_call(response).await?;
        Ok(())
    }

    /// Takes the person `id` off this account's workspace, renewing once on 401.
    pub async fn remove_person_kept(
        &self,
        kept: &KeptAccount,
        service: &Service,
        id: &str,
    ) -> Result<(), CallError> {
        kept_answer(kept, service, |access| async move {
            self.remove_person(&access, id).await
        })
        .await
    }

    /// Asks for the page to pay on for `seats` seats in `time_zone`.
    pub async fn checkout(
        &self,
        access: &str,
        seats: u64,
        time_zone: &str,
    ) -> Result<Checkout, CallError> {
        #[derive(Serialize)]
        struct Ask<'a> {
            seats: u64,
            time_zone: &'a str,
        }
        let response = self
            .builder(reqwest::Method::POST, "/v1/checkout", Some(access))?
            .json(&Ask { seats, time_zone })
            .send()
            .await
            .map_err(|_| CallError::Unreachable)?;
        let mut answer: Checkout = read_call(response).await?;
        answer.url = https_address(answer.url)?;
        Ok(answer)
    }

    /// Asks for the page to pay on, renewing the kept account's access token once on 401.
    pub async fn checkout_kept(
        &self,
        kept: &KeptAccount,
        service: &Service,
        seats: u64,
        time_zone: &str,
    ) -> Result<Checkout, CallError> {
        kept_answer(kept, service, |access| async move {
            self.checkout(&access, seats, time_zone).await
        })
        .await
    }

    /// Tells the service that this account wants `seats` seats once Cloud opens.
    pub async fn interest(&self, access: &str, seats: u64) -> Result<(), CallError> {
        #[derive(Serialize)]
        struct Ask {
            seats: u64,
        }
        let response = self
            .builder(reqwest::Method::POST, "/v1/interest", Some(access))?
            .json(&Ask { seats })
            .send()
            .await
            .map_err(|_| CallError::Unreachable)?;
        let _: serde_json::Value = read_call(response).await?;
        Ok(())
    }

    /// Tells the service the same, renewing the kept account's access token once on 401.
    pub async fn interest_kept(
        &self,
        kept: &KeptAccount,
        service: &Service,
        seats: u64,
    ) -> Result<(), CallError> {
        kept_answer(kept, service, |access| async move {
            self.interest(&access, seats).await
        })
        .await
    }

    /// What this account's plan is now.
    pub async fn plan(&self, access: &str) -> Result<Plan, CallError> {
        let response = self
            .builder(reqwest::Method::GET, "/v1/plan", Some(access))?
            .send()
            .await
            .map_err(|_| CallError::Unreachable)?;
        read_call(response).await
    }

    /// What this account's plan is now, renewing the kept account's access token once on 401.
    pub async fn plan_kept(
        &self,
        kept: &KeptAccount,
        service: &Service,
    ) -> Result<Plan, CallError> {
        kept_answer(
            kept,
            service,
            |access| async move { self.plan(&access).await },
        )
        .await
    }

    /// Changes the plan to `seats` seats and answers the new plan.
    pub async fn seats(&self, access: &str, seats: u64) -> Result<Plan, CallError> {
        #[derive(Serialize)]
        struct Ask {
            seats: u64,
        }
        let response = self
            .builder(reqwest::Method::POST, "/v1/seats", Some(access))?
            .json(&Ask { seats })
            .send()
            .await
            .map_err(|_| CallError::Unreachable)?;
        read_call(response).await
    }

    /// Changes the plan to `seats` seats, renewing the kept account's access token once on 401.
    pub async fn seats_kept(
        &self,
        kept: &KeptAccount,
        service: &Service,
        seats: u64,
    ) -> Result<Plan, CallError> {
        kept_answer(kept, service, |access| async move {
            self.seats(&access, seats).await
        })
        .await
    }

    /// Asks for the page with the card, the bills and the cancel button.
    pub async fn billing(&self, access: &str) -> Result<Billing, CallError> {
        let response = self
            .builder(reqwest::Method::POST, "/v1/billing", Some(access))?
            .send()
            .await
            .map_err(|_| CallError::Unreachable)?;
        let mut answer: Billing = read_call(response).await?;
        answer.url = https_address(answer.url)?;
        Ok(answer)
    }

    /// Asks for the billing page, renewing the kept account's access token once on 401.
    pub async fn billing_kept(
        &self,
        kept: &KeptAccount,
        service: &Service,
    ) -> Result<Billing, CallError> {
        kept_answer(kept, service, |access| async move {
            self.billing(&access).await
        })
        .await
    }

    /// Asks for the newest copy of the whole business.
    pub async fn copy(&self, access: &str) -> Result<CopyFile, CallError> {
        let response = self
            .builder(reqwest::Method::POST, "/v1/copy", Some(access))?
            .send()
            .await
            .map_err(|_| CallError::Unreachable)?;
        let answer: CopyFile = read_call(response).await?;
        if !allowed(&answer.url) {
            return Err(CallError::Other);
        }
        Ok(answer)
    }

    /// Asks for the newest copy, renewing the kept account's access token once on 401.
    pub async fn copy_kept(
        &self,
        kept: &KeptAccount,
        service: &Service,
    ) -> Result<CopyFile, CallError> {
        kept_answer(
            kept,
            service,
            |access| async move { self.copy(&access).await },
        )
        .await
    }

    /// The address of `path` on the service, when the service may be spoken to there.
    fn url(&self, path: &str) -> Result<String, CloudError> {
        let address = format!("{}{}", self.address.trim_end_matches('/'), path);
        if !allowed(&address) {
            return Err(CloudError::Unreachable);
        }
        Ok(address)
    }

    /// The HTTP client, when it could be made.
    fn http(&self) -> Result<&reqwest::Client, CloudError> {
        self.http.as_ref().ok_or(CloudError::Unreachable)
    }

    /// Builds one request to `path` on the service, with `access` when there is one.
    fn builder(
        &self,
        method: reqwest::Method,
        path: &str,
        access: Option<&str>,
    ) -> Result<reqwest::RequestBuilder, CallError> {
        let address = self.url(path).map_err(call_error)?;
        let mut builder = self.http().map_err(call_error)?.request(method, address);
        if let Some(access) = access {
            builder = builder.bearer_auth(access);
        }
        Ok(builder)
    }
}

/// What a refusal of the Cloud service means for a call about people, seats or bills.
fn call_error(error: CloudError) -> CallError {
    match error {
        CloudError::Unreachable => CallError::Unreachable,
        CloudError::SignInAgain => CallError::SignInAgain,
        CloudError::NoWorkspace => CallError::NoWorkspace,
        CloudError::Closed => CallError::Closed,
        CloudError::Starting { retry_after } => CallError::Starting { retry_after },
        CloudError::SlowDown { retry_after } => CallError::SlowDown { retry_after },
        CloudError::Other => CallError::Other,
    }
}

/// What a refused kept access token means for a call of the Cloud service.
fn call_access_error(error: AccessError) -> CallError {
    match error {
        AccessError::SignInAgain => CallError::SignInAgain,
        AccessError::Unreachable => CallError::Unreachable,
    }
}

/// Makes one call with the kept account's access token, renewing it once on 401.
async fn kept_answer<T, Fut>(
    kept: &KeptAccount,
    service: &Service,
    call: impl Fn(String) -> Fut,
) -> Result<T, CallError>
where
    Fut: std::future::Future<Output = Result<T, CallError>>,
{
    let access = kept
        .access_token(service)
        .await
        .map_err(call_access_error)?;
    match call(access).await {
        Err(CallError::SignInAgain) => {
            let access = kept
                .renew_access(service)
                .await
                .map_err(call_access_error)?;
            call(access).await
        }
        other => other,
    }
}

/// An address the app opens in the browser: https, and nothing else.
fn https_address(address: String) -> Result<String, CallError> {
    let url = reqwest::Url::parse(&address).map_err(|_| CallError::Other)?;
    if url.scheme() == "https"
        && url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none()
    {
        Ok(address)
    } else {
        Err(CallError::Other)
    }
}

/// Reads a JSON answer of a call, turning a refusal into its error.
async fn read_call<T: serde::de::DeserializeOwned>(
    response: reqwest::Response,
) -> Result<T, CallError> {
    let status = response.status().as_u16();
    let retry_after = retry_after(&response);
    if !(200..300).contains(&status) {
        let code = response
            .json::<serde_json::Value>()
            .await
            .ok()
            .and_then(|value| {
                value
                    .get("error")
                    .and_then(|code| code.as_str())
                    .map(str::to_string)
            });
        return Err(code_error(status, code.as_deref(), retry_after));
    }
    let bytes = response.bytes().await.map_err(|_| CallError::Unreachable)?;
    serde_json::from_slice(&bytes).map_err(|_| CallError::Other)
}

/// The error for a status and the code the service gave with it.
fn code_error(status: u16, code: Option<&str>, retry_after: Option<u64>) -> CallError {
    match (status, code) {
        (401, _) => CallError::SignInAgain,
        (402, Some("card")) => CallError::Card,
        (402, _) => CallError::Closed,
        (403, Some("not_yours")) => CallError::NotYours,
        (404, Some("no_workspace")) => CallError::NoWorkspace,
        (404, Some("no_copy")) => CallError::NoCopy,
        (409, Some("no_seat")) => CallError::NoSeat,
        (409, Some("already")) => CallError::Already,
        (409, Some("seats_in_use")) => CallError::SeatsInUse,
        (409, Some("ends")) => CallError::Ends,
        (409, Some("no_subscription")) => CallError::NoSubscription,
        (422, Some("bad_email")) => CallError::BadEmail,
        (429, _) => retry_after.map_or(CallError::Other, |retry_after| CallError::SlowDown {
            retry_after,
        }),
        (503, _) => retry_after.map_or(CallError::Other, |retry_after| CallError::Starting {
            retry_after,
        }),
        _ => CallError::Other,
    }
}

/// What a refusal to hand out a token means for a call on the Cloud service.
fn access_error(error: AccessError) -> CloudError {
    match error {
        AccessError::SignInAgain => CloudError::SignInAgain,
        AccessError::Unreachable => CloudError::Unreachable,
    }
}

/// Reads a JSON answer, turning a refusal into its error.
async fn read<T: serde::de::DeserializeOwned>(
    response: reqwest::Response,
) -> Result<T, CloudError> {
    let status = response.status().as_u16();
    let retry_after = retry_after(&response);
    if !(200..300).contains(&status) {
        return Err(status_error(status, retry_after));
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|_| CloudError::Unreachable)?;
    serde_json::from_slice(&bytes).map_err(|_| CloudError::Other)
}

/// The Cloud error for this status and seconds to wait.
fn status_error(status: u16, retry_after: Option<u64>) -> CloudError {
    match status {
        401 => CloudError::SignInAgain,
        402 => CloudError::Closed,
        404 => CloudError::NoWorkspace,
        429 => retry_after.map_or(CloudError::Other, |retry_after| CloudError::SlowDown {
            retry_after,
        }),
        503 => retry_after.map_or(CloudError::Other, |retry_after| CloudError::Starting {
            retry_after,
        }),
        _ => CloudError::Other,
    }
}

/// The seconds `Retry-After` names, when present and whole.
fn retry_after(response: &reqwest::Response) -> Option<u64> {
    response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(parse_seconds)
}

/// A non-negative whole number of seconds, as `Retry-After` says it.
fn parse_seconds(text: &str) -> Option<u64> {
    let text = text.trim();
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_answers_become_their_errors() {
        assert_eq!(status_error(401, None), CloudError::SignInAgain);
        assert_eq!(status_error(402, None), CloudError::Closed);
        assert_eq!(status_error(404, None), CloudError::NoWorkspace);
        assert_eq!(
            status_error(429, Some(12)),
            CloudError::SlowDown { retry_after: 12 }
        );
        assert_eq!(
            status_error(503, Some(3)),
            CloudError::Starting { retry_after: 3 }
        );
        assert_eq!(status_error(503, None), CloudError::Other);
        assert_eq!(status_error(302, None), CloudError::Other);
        assert_eq!(parse_seconds(" 7 "), Some(7));
        assert_eq!(parse_seconds("Wed, 21 Oct 2015 07:28:00 GMT"), None);
    }
}
