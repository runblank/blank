//! Outlook's provider: Microsoft Graph with the refresh token from Microsoft sign-in.

use std::{
    collections::{BTreeSet, VecDeque},
    time::{Duration, Instant},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use reqwest::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{
    Attachment, Batch, BoxFuture, Email, Error, Folder, NEWEST, Outgoing, OutgoingAttachment,
    Party, Place, Provider, Sent, html_to_text,
};

/// The app id Blank signs in to Microsoft with. It is public, not a secret.
pub const CLIENT_ID: &str = "23a75949-688d-4c96-bc1c-7da06227a02f";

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

/// The most bytes one email's attachments may take together.
const MOST_ATTACHMENT_BYTES: u64 = 20 * 1024 * 1024;

/// Above this many bytes in all, Graph wants attachments sent through upload sessions.
const SIMPLE_ATTACHMENT_BYTES: u64 = 3 * 1024 * 1024;

/// Asks Microsoft to name something by an id that stays the same when it moves.
const PREFER_ID: &str = "IdType=\"ImmutableId\"";

/// Asks for immutable ids and the text of a message's body.
const PREFER_MESSAGE: &str = "IdType=\"ImmutableId\", outlook.body-content-type=\"text\"";

/// The message fields Blank keeps.
const MESSAGE_SELECT: &str = "id,conversationId,internetMessageId,internetMessageHeaders,\
parentFolderId,subject,body,from,toRecipients,ccRecipients,bccRecipients,sentDateTime,\
receivedDateTime,isRead,hasAttachments";

/// The fields a delta link keeps for each changed email.
const DELTA_SELECT: &str = "id,receivedDateTime,conversationId";

/// The most emails one delta page asks for.
const DELTA_PAGE: &str = "500";

/// The shape of a kept place, so one from an older version starts over.
const VERSION: u8 = 2;

/// Where one attachment of one email is fetched from.
#[derive(Serialize, Deserialize)]
struct AttachmentPlace {
    message: String,
    attachment: String,
}

/// One folder Outlook keeps, and which folder in Blank it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownFolder {
    pub id: String,
    pub folder: Folder,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GraphFolder {
    id: Option<String>,
    child_folder_count: Option<u32>,
}

#[derive(Deserialize)]
struct GraphFolderPage {
    #[serde(default)]
    value: Vec<serde_json::Value>,
    #[serde(rename = "@odata.nextLink")]
    next: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GraphMessage {
    id: Option<String>,
    conversation_id: Option<String>,
    internet_message_id: Option<String>,
    internet_message_headers: Option<Vec<GraphHeader>>,
    subject: Option<String>,
    body: Option<GraphBody>,
    from: Option<GraphRecipient>,
    to_recipients: Option<Vec<GraphRecipient>>,
    cc_recipients: Option<Vec<GraphRecipient>>,
    bcc_recipients: Option<Vec<GraphRecipient>>,
    sent_date_time: Option<String>,
    received_date_time: Option<String>,
    is_read: Option<bool>,
    has_attachments: Option<bool>,
}

#[derive(Deserialize)]
struct GraphHeader {
    #[serde(default)]
    name: String,
    #[serde(default)]
    value: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GraphBody {
    content_type: Option<String>,
    content: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GraphRecipient {
    email_address: Option<GraphEmailAddress>,
}

#[derive(Deserialize)]
struct GraphEmailAddress {
    name: Option<String>,
    address: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GraphAttachment {
    id: Option<String>,
    name: Option<String>,
    content_type: Option<String>,
    size: Option<i64>,
}

#[derive(Deserialize)]
struct GraphAttachmentPage {
    #[serde(default)]
    value: Vec<serde_json::Value>,
    #[serde(rename = "@odata.nextLink")]
    next: Option<String>,
}

#[derive(Deserialize)]
struct MessagePage {
    #[serde(default)]
    value: Vec<serde_json::Value>,
    #[serde(rename = "@odata.nextLink")]
    next: Option<String>,
    #[serde(rename = "@odata.deltaLink")]
    delta: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct StoredPlace {
    version: u8,
    /// Emails received at or after this time belong to the first look and after.
    cutoff: String,
    /// Whether the first look at the mailbox has not finished yet.
    initial: bool,
    #[serde(default)]
    folders: Vec<FolderSync>,
    #[serde(default)]
    scan: Option<ScanState>,
    /// Provider ids of emails Blank has from the first look onwards.
    #[serde(default)]
    known: BTreeSet<String>,
    /// Conversations Blank has taken an email from.
    #[serde(default)]
    conversations: BTreeSet<String>,
}

#[derive(Serialize, Deserialize)]
struct FolderSync {
    id: String,
    folder: FolderKind,
    sync: SyncState,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum FolderKind {
    Inbox,
    Sent,
    Archive,
}

impl FolderKind {
    fn of(folder: Folder) -> FolderKind {
        match folder {
            Folder::Inbox => FolderKind::Inbox,
            Folder::Sent => FolderKind::Sent,
            Folder::Archive => FolderKind::Archive,
        }
    }

    fn to_folder(self) -> Folder {
        match self {
            FolderKind::Inbox => Folder::Inbox,
            FolderKind::Sent => Folder::Sent,
            FolderKind::Archive => Folder::Archive,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "stage", rename_all = "snake_case")]
enum SyncState {
    /// No delta link yet: the folder's first look with the cutoff filter.
    Prime,
    Delta {
        link: String,
    },
}

#[derive(Serialize, Deserialize)]
struct ScanState {
    index: usize,
    #[serde(default)]
    next: Option<String>,
}

/// What became of an email Microsoft said left one folder.
enum Resolved {
    Email(Box<Email>),
    Gone(String),
    Skip,
}

/// The draft Outlook holds while one email is sent.
struct Draft {
    id: String,
    thread: String,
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

    /// Lists every folder Outlook keeps, leaving out drafts, outbox, junk and Deleted Items.
    pub async fn list_folders(&self) -> Result<Vec<KnownFolder>, Error> {
        let inbox = self.well_known_folder("inbox").await?;
        let sent = self.well_known_folder("sentitems").await?;
        let excluded = [
            self.well_known_folder("drafts").await?,
            self.well_known_folder("outbox").await?,
            self.well_known_folder("junkemail").await?,
            self.well_known_folder("deleteditems").await?,
        ];
        let mut queue: VecDeque<Option<String>> = VecDeque::new();
        queue.push_back(None);
        let mut discovered: Vec<GraphFolder> = Vec::new();
        let select = query_pairs(&[("$top", "100"), ("$select", "id,childFolderCount")]);
        while let Some(parent) = queue.pop_front() {
            let mut url = match &parent {
                None => format!("{}/me/mailFolders?{select}", self.graph),
                Some(id) => format!(
                    "{}/me/mailFolders/{}/childFolders?{select}",
                    self.graph,
                    encode_segment(id)
                ),
            };
            loop {
                let response = self
                    .graph(Method::GET, &url, &[("Prefer", PREFER_ID)], None)
                    .await?;
                if !response.status().is_success() {
                    return Err(answer_error(response.status()));
                }
                let page: GraphFolderPage = response.json().await.map_err(|_| bad_answer())?;
                for item in page.value {
                    let Ok(folder) = serde_json::from_value::<GraphFolder>(item) else {
                        continue;
                    };
                    let Some(id) = folder
                        .id
                        .as_deref()
                        .map(str::trim)
                        .filter(|id| !id.is_empty())
                        .map(str::to_string)
                    else {
                        continue;
                    };
                    if folder.child_folder_count.unwrap_or(0) > 0 {
                        queue.push_back(Some(id));
                    }
                    discovered.push(folder);
                }
                match page.next {
                    Some(next) => url = next,
                    None => break,
                }
            }
        }
        let mut folders = Vec::new();
        for folder in discovered {
            let Some(id) = folder
                .id
                .as_deref()
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_string)
            else {
                continue;
            };
            let kind = if inbox.as_deref() == Some(id.as_str()) {
                Folder::Inbox
            } else if sent.as_deref() == Some(id.as_str()) {
                Folder::Sent
            } else if excluded.iter().flatten().any(|excluded| excluded == &id) {
                continue;
            } else {
                Folder::Archive
            };
            folders.push(KnownFolder { id, folder: kind });
        }
        Ok(folders)
    }

    /// The id of one well-known folder, when the mailbox has it.
    async fn well_known_folder(&self, name: &str) -> Result<Option<String>, Error> {
        let url = format!(
            "{}/me/mailFolders/{}?$select=id",
            self.graph,
            encode_segment(name)
        );
        let response = self
            .graph(Method::GET, &url, &[("Prefer", PREFER_ID)], None)
            .await?;
        let status = response.status();
        if status == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(answer_error(status));
        }
        let document: serde_json::Value = response.json().await.map_err(|_| bad_answer())?;
        Ok(document
            .get("id")
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(str::to_string))
    }

    /// Sends one email and answers the ids of the copy in Sent Items.
    pub async fn send_email(&self, email: &Outgoing) -> Result<Sent, Error> {
        let total: u64 = email
            .attachments
            .iter()
            .map(|attachment| attachment.bytes.len() as u64)
            .sum();
        if total > MOST_ATTACHMENT_BYTES {
            return Err(Error::Other(
                "the attachments are too large to send".to_string(),
            ));
        }
        let draft = match email.reply_to.as_deref() {
            Some(reply_to) => self.begin_reply(reply_to).await?,
            None => self.create_draft(email).await?,
        };
        let sent = async {
            if email.reply_to.is_some() {
                self.update_draft(&draft.id, email).await?;
            }
            self.add_attachments(&draft.id, &email.attachments, total)
                .await?;
            self.send_draft(&draft.id).await
        }
        .await;
        if let Err(error) = sent {
            if matches!(error, Error::MaybeSent) {
                return Err(error);
            }
            let _ = self.delete_draft(&draft.id).await;
            return Err(error);
        }
        let (provider_id, provider_thread_id) = match self.sent_copy(&draft).await {
            Some((id, thread)) => (id, thread),
            None => (draft.id, draft.thread),
        };
        Ok(Sent {
            provider_id,
            provider_thread_id,
        })
    }

    /// Finds the copy of a just-sent email in Sent Items, which may have a new id.
    async fn sent_copy(&self, draft: &Draft) -> Option<(String, String)> {
        let url = format!(
            "{}/me/mailFolders/sentitems/messages?{}",
            self.graph,
            query_pairs(&[
                ("$top", "10"),
                ("$orderby", "sentDateTime desc"),
                ("$select", "id,conversationId"),
            ])
        );
        let response = self
            .graph(Method::GET, &url, &[("Prefer", PREFER_ID)], None)
            .await
            .ok()?;
        if !response.status().is_success() {
            return None;
        }
        let page: MessagePage = response.json().await.ok()?;
        for item in page.value {
            let Some(id) = item.get("id").and_then(|value| value.as_str()) else {
                continue;
            };
            let Some(thread) = item.get("conversationId").and_then(|value| value.as_str()) else {
                continue;
            };
            if thread == draft.thread && !id.is_empty() {
                return Some((id.to_string(), thread.to_string()));
            }
        }
        None
    }

    /// Makes a draft email in the Drafts folder.
    async fn create_draft(&self, email: &Outgoing) -> Result<Draft, Error> {
        let url = format!("{}/me/messages", self.graph);
        let body = draft_body(email);
        let response = self
            .graph(Method::POST, &url, &[("Prefer", PREFER_ID)], Some(&body))
            .await?;
        if !response.status().is_success() {
            return Err(answer_error(response.status()));
        }
        let value: serde_json::Value = response.json().await.map_err(|_| bad_answer())?;
        parse_draft(&value)
    }

    /// Makes a reply draft in the conversation of the email with this provider id.
    async fn begin_reply(&self, reply_to: &str) -> Result<Draft, Error> {
        let url = self.message_url(reply_to, "/createReply");
        let response = self
            .graph(Method::POST, &url, &[("Prefer", PREFER_ID)], None)
            .await?;
        if !response.status().is_success() {
            return Err(answer_error(response.status()));
        }
        let value: serde_json::Value = response.json().await.map_err(|_| bad_answer())?;
        parse_draft(&value)
    }

    /// Puts what the person wrote on a reply draft.
    async fn update_draft(&self, draft_id: &str, email: &Outgoing) -> Result<(), Error> {
        let url = self.message_url(draft_id, "");
        let body = draft_body(email);
        let response = self
            .graph(Method::PATCH, &url, &[("Prefer", PREFER_ID)], Some(&body))
            .await?;
        if !response.status().is_success() {
            return Err(answer_error(response.status()));
        }
        Ok(())
    }

    /// Adds every attachment to a draft, through upload sessions when they are large.
    async fn add_attachments(
        &self,
        draft_id: &str,
        attachments: &[OutgoingAttachment],
        total: u64,
    ) -> Result<(), Error> {
        for attachment in attachments {
            if total <= SIMPLE_ATTACHMENT_BYTES || attachment.bytes.is_empty() {
                self.add_simple_attachment(draft_id, attachment).await?;
            } else {
                self.add_upload_attachment(draft_id, attachment).await?;
            }
        }
        Ok(())
    }

    /// Adds one attachment that fits in Graph's ordinary attachment call.
    async fn add_simple_attachment(
        &self,
        draft_id: &str,
        attachment: &OutgoingAttachment,
    ) -> Result<(), Error> {
        let url = format!("{}/attachments", self.message_url(draft_id, ""));
        let body = json!({
            "@odata.type": "#microsoft.graph.fileAttachment",
            "name": attachment.name,
            "contentType": mime_for(&attachment.name),
            "contentBytes": STANDARD.encode(&attachment.bytes),
        });
        let response = self
            .graph(Method::POST, &url, &[("Prefer", PREFER_ID)], Some(&body))
            .await?;
        if !response.status().is_success() {
            return Err(answer_error(response.status()));
        }
        Ok(())
    }

    /// Adds one attachment through an upload session, in chunks Graph accepts.
    async fn add_upload_attachment(
        &self,
        draft_id: &str,
        attachment: &OutgoingAttachment,
    ) -> Result<(), Error> {
        let url = format!(
            "{}/attachments/createUploadSession",
            self.message_url(draft_id, "")
        );
        let body = json!({
            "AttachmentItem": {
                "attachmentType": "file",
                "name": attachment.name,
                "size": attachment.bytes.len(),
                "contentType": mime_for(&attachment.name),
            }
        });
        let response = self
            .graph(Method::POST, &url, &[("Prefer", PREFER_ID)], Some(&body))
            .await?;
        if !response.status().is_success() {
            return Err(answer_error(response.status()));
        }
        let document: serde_json::Value = response.json().await.map_err(|_| bad_answer())?;
        let upload_url = document
            .get("uploadUrl")
            .and_then(|value| value.as_str())
            .filter(|url| !url.is_empty())
            .ok_or_else(|| Error::Other("Microsoft Graph gave no upload address".to_string()))?;
        let total = attachment.bytes.len();
        let chunk_size = 320 * 1024 * 8;
        let mut start = 0;
        while start < total {
            let end = (start + chunk_size).min(total);
            let range = format!("bytes {start}-{}/{total}", end - 1);
            let chunk = attachment.bytes[start..end].to_vec();
            let mut throttles = 0;
            loop {
                let sent = self
                    .http
                    .put(upload_url)
                    .header(reqwest::header::CONTENT_RANGE, &range)
                    .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
                    .body(chunk.clone())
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
                if !status.is_success() {
                    return Err(if status.is_server_error() {
                        Error::Unreachable
                    } else {
                        answer_error(status)
                    });
                }
                break;
            }
            start = end;
        }
        Ok(())
    }

    /// Sends a draft, which moves its copy to Sent Items.
    async fn send_draft(&self, draft_id: &str) -> Result<(), Error> {
        let url = self.message_url(draft_id, "/send");
        let mut refreshed = false;
        let mut throttles = 0;
        loop {
            let token = self.access_token(refreshed).await?;
            let sent = self
                .http
                .post(&url)
                .bearer_auth(&token)
                .header("Prefer", PREFER_ID)
                .send()
                .await;
            let response = match sent {
                Ok(response) => response,
                Err(error) if error.is_connect() => return Err(Error::Unreachable),
                Err(_) => return self.after_send_lost(draft_id, Error::Unreachable).await,
            };
            let status = response.status();
            if status == StatusCode::UNAUTHORIZED && !refreshed {
                refreshed = true;
                continue;
            }
            if status == StatusCode::TOO_MANY_REQUESTS && throttles < 4 {
                let wait = retry_after(response.headers()).unwrap_or(1);
                tokio::time::sleep(Duration::from_secs(wait.min(300))).await;
                throttles += 1;
                continue;
            }
            if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
                return Err(Error::Refused);
            }
            if status.is_server_error() {
                return self.after_send_lost(draft_id, answer_error(status)).await;
            }
            if !status.is_success() {
                return Err(answer_error(status));
            }
            return Ok(());
        }
    }

    /// When a send's answer was lost, asks whether the draft is still a draft. A draft
    /// still there was not sent and is taken away. One that is gone was sent. When nobody
    /// answers, it may have been sent and must be neither deleted nor sent again.
    async fn after_send_lost(&self, draft_id: &str, not_sent: Error) -> Result<(), Error> {
        match self.draft_still_draft(draft_id).await {
            Some(true) => Err(not_sent),
            Some(false) => Ok(()),
            None => Err(Error::MaybeSent),
        }
    }

    /// Whether the message with this id is still a draft, when Microsoft answers.
    async fn draft_still_draft(&self, draft_id: &str) -> Option<bool> {
        let url = format!(
            "{}?{}",
            self.message_url(draft_id, ""),
            query_pairs(&[("$select", "id,isDraft")])
        );
        let response = self
            .graph(Method::GET, &url, &[("Prefer", PREFER_ID)], None)
            .await
            .ok()?;
        if !response.status().is_success() {
            return None;
        }
        let document: serde_json::Value = response.json().await.ok()?;
        document.get("isDraft").and_then(|value| value.as_bool())
    }

    /// Removes a draft that will not be sent.
    async fn delete_draft(&self, draft_id: &str) -> Result<(), Error> {
        let url = self.message_url(draft_id, "");
        let response = self
            .graph(Method::DELETE, &url, &[("Prefer", PREFER_ID)], None)
            .await?;
        let status = response.status();
        if status.is_success() || status == StatusCode::NOT_FOUND {
            Ok(())
        } else {
            Err(answer_error(status))
        }
    }

    /// Gives the next batch of changes from `place`. With no place it starts with the newest
    /// `NEWEST` emails and the rest of their conversations.
    pub async fn fetch_batches(&self, place: Option<&Place>) -> Result<Batch, Error> {
        let mut state = match load_place(place)? {
            Some(state) => state,
            None => self.fresh_place().await?,
        };
        if state.initial {
            return self.first_look(&mut state).await;
        }
        if state.scan.is_none() {
            self.refresh_folders(&mut state).await?;
            if state.folders.is_empty() {
                return batch_at(&state, Vec::new(), Vec::new(), false);
            }
            state.scan = Some(ScanState {
                index: 0,
                next: None,
            });
        }
        let (emails, gone) = self.advance_delta(&mut state).await?;
        let more = state.scan.is_some();
        batch_at(&state, emails, gone, more)
    }

    /// Finds folders that were made since the last look and drops ones that are gone.
    async fn refresh_folders(&self, state: &mut StoredPlace) -> Result<(), Error> {
        let listed = self.list_folders().await?;
        state
            .folders
            .retain(|folder| listed.iter().any(|known| known.id == folder.id));
        for known in listed {
            if let Some(existing) = state
                .folders
                .iter_mut()
                .find(|folder| folder.id == known.id)
            {
                existing.folder = FolderKind::of(known.folder);
            } else {
                state.folders.push(FolderSync {
                    id: known.id,
                    folder: FolderKind::of(known.folder),
                    sync: SyncState::Prime,
                });
            }
        }
        Ok(())
    }

    /// Reads the newest emails of the whole mailbox and answers the time of the `NEWEST`
    /// newest among the folders Blank keeps.
    async fn newest_cutoff(&self, folders: &[KnownFolder]) -> Result<String, Error> {
        let kept: BTreeSet<&str> = folders.iter().map(|folder| folder.id.as_str()).collect();
        let mut times = Vec::new();
        let top = NEWEST.to_string();
        let mut url = format!(
            "{}/me/messages?{}",
            self.graph,
            query_pairs(&[
                ("$top", top.as_str()),
                ("$orderby", "receivedDateTime desc"),
                ("$select", "receivedDateTime,parentFolderId"),
            ])
        );
        loop {
            let response = self
                .graph(Method::GET, &url, &[("Prefer", PREFER_ID)], None)
                .await?;
            let status = response.status();
            if !status.is_success() {
                return Err(answer_error(status));
            }
            let page: MessagePage = response.json().await.map_err(|_| bad_answer())?;
            let before = page.value.len();
            for item in page.value {
                if times.len() >= NEWEST {
                    break;
                }
                let parent = item.get("parentFolderId").and_then(|value| value.as_str());
                if !parent.is_some_and(|parent| kept.contains(parent.trim())) {
                    continue;
                }
                if let Some(received) = item
                    .get("receivedDateTime")
                    .and_then(|value| value.as_str())
                {
                    times.push(received.to_string());
                }
            }
            if times.len() >= NEWEST {
                break;
            }
            match page.next {
                Some(next) if before > 0 => url = next,
                _ => break,
            }
        }
        if times.len() >= NEWEST {
            Ok(times[NEWEST - 1].clone())
        } else if let Some(oldest) = times.last() {
            Ok(oldest.clone())
        } else {
            Ok("1970-01-01T00:00:00Z".to_string())
        }
    }

    /// The place a mailbox starts from: every folder Blank keeps and the cutoff of its
    /// newest `NEWEST` emails.
    async fn fresh_place(&self) -> Result<StoredPlace, Error> {
        let listed = self.list_folders().await?;
        let cutoff = self.newest_cutoff(&listed).await?;
        let folders = listed
            .into_iter()
            .map(|known| FolderSync {
                id: known.id,
                folder: FolderKind::of(known.folder),
                sync: SyncState::Prime,
            })
            .collect();
        Ok(StoredPlace {
            version: VERSION,
            cutoff,
            initial: true,
            folders,
            scan: None,
            known: BTreeSet::new(),
            conversations: BTreeSet::new(),
        })
    }

    /// The first look at a mailbox: its newest emails, with the conversations they are in.
    async fn first_look(&self, state: &mut StoredPlace) -> Result<Batch, Error> {
        let cutoff = state.cutoff.clone();
        let mut seen = BTreeSet::new();
        let mut emails = Vec::new();
        let mut expand = BTreeSet::new();
        for index in 0..state.folders.len() {
            let folder_id = state.folders[index].id.clone();
            let folder = state.folders[index].folder.to_folder();
            let mut next = None;
            loop {
                let url = match next {
                    Some(next) => next,
                    None => delta_url(&self.graph, &folder_id, &cutoff),
                };
                let response = self
                    .graph(Method::GET, &url, &[("Prefer", PREFER_MESSAGE)], None)
                    .await?;
                let status = response.status();
                if status == StatusCode::GONE {
                    return Err(Error::PlaceTooOld);
                }
                if !status.is_success() {
                    return Err(answer_error(status));
                }
                let page: MessagePage = response.json().await.map_err(|_| bad_answer())?;
                for item in page.value {
                    if item.get("@removed").is_some() {
                        continue;
                    }
                    let Some(id) = message_id_of(&item) else {
                        continue;
                    };
                    let received = item
                        .get("receivedDateTime")
                        .and_then(|value| value.as_str());
                    if !on_or_after(received, &cutoff) {
                        continue;
                    }
                    if state.known.contains(&id) || !seen.insert(id.clone()) {
                        continue;
                    }
                    match self.fetch_message(&id, folder).await {
                        Ok(Some(email)) => {
                            state.known.insert(id);
                            state.conversations.insert(email.provider_thread_id.clone());
                            expand.insert(email.provider_thread_id.clone());
                            emails.push(email);
                        }
                        Ok(None) => {
                            seen.remove(&id);
                        }
                        Err(
                            error @ (Error::Refused
                            | Error::Unreachable
                            | Error::PlaceTooOld
                            | Error::MaybeSent),
                        ) => return Err(error),
                        Err(_) => {
                            seen.remove(&id);
                        }
                    }
                }
                if let Some(link) = page.next {
                    next = Some(link);
                } else if let Some(link) = page.delta {
                    state.folders[index].sync = SyncState::Delta { link };
                    break;
                } else {
                    return Err(bad_answer());
                }
            }
        }
        for conversation in expand {
            self.add_conversation(state, &conversation, &mut seen, &mut emails)
                .await?;
        }
        state.initial = false;
        batch_at(state, emails, Vec::new(), false)
    }

    /// Adds the emails of one conversation that Blank does not have yet, from any folder
    /// Blank keeps.
    async fn add_conversation(
        &self,
        state: &mut StoredPlace,
        conversation: &str,
        seen: &mut BTreeSet<String>,
        emails: &mut Vec<Email>,
    ) -> Result<(), Error> {
        let filter = format!("conversationId eq '{}'", conversation.replace('\'', "''"));
        let mut url = format!(
            "{}/me/messages?{}",
            self.graph,
            query_pairs(&[
                ("$top", "100"),
                ("$select", "id,parentFolderId"),
                ("$filter", filter.as_str()),
            ])
        );
        let folders: Vec<(String, FolderKind)> = state
            .folders
            .iter()
            .map(|folder| (folder.id.clone(), folder.folder))
            .collect();
        loop {
            let response = self
                .graph(Method::GET, &url, &[("Prefer", PREFER_ID)], None)
                .await?;
            let status = response.status();
            if !status.is_success() {
                return Err(answer_error(status));
            }
            let page: MessagePage = response.json().await.map_err(|_| bad_answer())?;
            for item in page.value {
                let Some(id) = message_id_of(&item) else {
                    continue;
                };
                if state.known.contains(&id) || seen.contains(&id) {
                    continue;
                }
                let Some(parent) = item
                    .get("parentFolderId")
                    .and_then(|value| value.as_str())
                    .map(str::trim)
                else {
                    continue;
                };
                let Some((_, folder)) = folders.iter().find(|(folder, _)| folder == parent) else {
                    continue;
                };
                seen.insert(id.clone());
                match self.fetch_message(&id, folder.to_folder()).await {
                    Ok(Some(email)) => {
                        state.known.insert(id);
                        state.conversations.insert(conversation.to_string());
                        emails.push(email);
                    }
                    Ok(None) => {
                        seen.remove(&id);
                    }
                    Err(
                        error @ (Error::Refused
                        | Error::Unreachable
                        | Error::PlaceTooOld
                        | Error::MaybeSent),
                    ) => return Err(error),
                    Err(_) => {
                        seen.remove(&id);
                    }
                }
            }
            match page.next {
                Some(next) => url = next,
                None => break,
            }
        }
        Ok(())
    }

    /// Reads one page of changes for one folder of the round under way.
    async fn advance_delta(
        &self,
        state: &mut StoredPlace,
    ) -> Result<(Vec<Email>, Vec<String>), Error> {
        let Some(scan) = state.scan.as_ref() else {
            return Ok((Vec::new(), Vec::new()));
        };
        let index = scan.index;
        if index >= state.folders.len() {
            state.scan = None;
            return Ok((Vec::new(), Vec::new()));
        }
        let next = scan.next.clone();
        let folder_kind = state.folders[index].folder;
        let cutoff = state.cutoff.clone();
        let mut prime = false;
        let url = match (&state.folders[index].sync, next) {
            (SyncState::Delta { .. }, Some(next)) => next,
            (SyncState::Delta { link }, None) => link.clone(),
            (SyncState::Prime, Some(next)) => {
                prime = true;
                next
            }
            (SyncState::Prime, None) => {
                prime = true;
                let folder_id = state.folders[index].id.clone();
                delta_url(&self.graph, &folder_id, &cutoff)
            }
        };
        let folders: Vec<(String, FolderKind)> = state
            .folders
            .iter()
            .map(|folder| (folder.id.clone(), folder.folder))
            .collect();
        let response = self
            .graph(Method::GET, &url, &[("Prefer", PREFER_MESSAGE)], None)
            .await?;
        let status = response.status();
        if status == StatusCode::GONE {
            return Err(Error::PlaceTooOld);
        }
        if !status.is_success() {
            return Err(answer_error(status));
        }
        let page: MessagePage = response.json().await.map_err(|_| bad_answer())?;
        let mut emails = Vec::new();
        let mut gone = Vec::new();
        let mut seen = BTreeSet::new();
        let mut expand = BTreeSet::new();
        for item in page.value {
            if item.get("@removed").is_some() {
                let Some(id) = message_id_of(&item) else {
                    continue;
                };
                if !state.known.contains(&id) {
                    continue;
                }
                match self.resolve_removed(&id, &folders).await {
                    Ok(Resolved::Email(email)) => {
                        if seen.insert(email.provider_id.clone()) {
                            emails.push(*email);
                        }
                    }
                    Ok(Resolved::Gone(id)) => {
                        state.known.remove(&id);
                        if seen.insert(id.clone()) {
                            gone.push(id);
                        }
                    }
                    Ok(Resolved::Skip) => {}
                    Err(error @ (Error::Refused | Error::Unreachable | Error::PlaceTooOld)) => {
                        return Err(error);
                    }
                    Err(_) => {}
                }
                continue;
            }
            let Some(id) = message_id_of(&item) else {
                continue;
            };
            let received = item
                .get("receivedDateTime")
                .and_then(|value| value.as_str());
            let in_window = on_or_after(received, &cutoff);
            let known = state.known.contains(&id);
            if prime && (known || !in_window) {
                continue;
            }
            let conversation = item.get("conversationId").and_then(|value| value.as_str());
            let in_known_conversation =
                conversation.is_some_and(|conversation| state.conversations.contains(conversation));
            if !known && !in_window && !in_known_conversation {
                continue;
            }
            if seen.contains(&id) {
                continue;
            }
            match self.fetch_message(&id, folder_kind.to_folder()).await {
                Ok(Some(email)) => {
                    seen.insert(id.clone());
                    state.known.insert(id);
                    state.conversations.insert(email.provider_thread_id.clone());
                    if !known {
                        expand.insert(email.provider_thread_id.clone());
                    }
                    emails.push(email);
                }
                Ok(None) => {}
                Err(
                    error @ (Error::Refused
                    | Error::Unreachable
                    | Error::PlaceTooOld
                    | Error::MaybeSent),
                ) => return Err(error),
                Err(_) => {}
            }
        }
        for conversation in expand {
            self.add_conversation(state, &conversation, &mut seen, &mut emails)
                .await?;
        }
        let len = state.folders.len();
        if let Some(next) = page.next {
            if let Some(scan) = state.scan.as_mut() {
                scan.next = Some(next);
            }
        } else if let Some(link) = page.delta {
            state.folders[index].sync = SyncState::Delta { link };
            let finished = if let Some(scan) = state.scan.as_mut() {
                scan.next = None;
                scan.index += 1;
                scan.index >= len
            } else {
                false
            };
            if finished {
                state.scan = None;
            }
        } else {
            return Err(bad_answer());
        }
        Ok((emails, gone))
    }

    /// Tells whether a removed email moved to another kept folder or is gone from Blank.
    async fn resolve_removed(
        &self,
        id: &str,
        folders: &[(String, FolderKind)],
    ) -> Result<Resolved, Error> {
        let url = format!(
            "{}?{}",
            self.message_url(id, ""),
            query_pairs(&[("$select", MESSAGE_SELECT)])
        );
        let response = self
            .graph(Method::GET, &url, &[("Prefer", PREFER_MESSAGE)], None)
            .await?;
        let status = response.status();
        if status == StatusCode::NOT_FOUND {
            return Ok(Resolved::Gone(id.to_string()));
        }
        if !status.is_success() {
            return Err(answer_error(status));
        }
        let value: serde_json::Value = response.json().await.map_err(|_| bad_answer())?;
        let Some(parent) = value
            .get("parentFolderId")
            .and_then(|id| id.as_str())
            .map(str::trim)
        else {
            return Ok(Resolved::Skip);
        };
        let Some((_, kind)) = folders.iter().find(|(folder, _)| folder == parent) else {
            return Ok(Resolved::Gone(id.to_string()));
        };
        match self.email_of_item(value, kind.to_folder()).await {
            Ok(Some(email)) => Ok(Resolved::Email(Box::new(email))),
            Ok(None) => Ok(Resolved::Skip),
            Err(error @ (Error::Refused | Error::Unreachable | Error::PlaceTooOld)) => Err(error),
            Err(_) => Ok(Resolved::Skip),
        }
    }

    /// Fetches one email by its provider id, as it stands in `folder`.
    pub async fn fetch_message(&self, id: &str, folder: Folder) -> Result<Option<Email>, Error> {
        let url = format!(
            "{}?{}",
            self.message_url(id, ""),
            query_pairs(&[("$select", MESSAGE_SELECT)])
        );
        let response = self
            .graph(Method::GET, &url, &[("Prefer", PREFER_MESSAGE)], None)
            .await?;
        let status = response.status();
        if status == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(answer_error(status));
        }
        let value: serde_json::Value = response.json().await.map_err(|_| bad_answer())?;
        self.email_of_item(value, folder).await
    }

    /// Reads one message as Graph gave it into an email, or nothing when it cannot be read.
    async fn email_of_item(
        &self,
        value: serde_json::Value,
        folder: Folder,
    ) -> Result<Option<Email>, Error> {
        let Ok(message) = serde_json::from_value::<GraphMessage>(value) else {
            return Ok(None);
        };
        let Some(id) = message
            .id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(str::to_string)
        else {
            return Ok(None);
        };
        let thread = message
            .conversation_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .unwrap_or(&id)
            .to_string();
        let attachments = if message.has_attachments.unwrap_or(false) {
            self.fetch_attachments(&id).await?
        } else {
            Vec::new()
        };
        let headers = message.internet_message_headers.unwrap_or_default();
        let message_id = header_value(&headers, "message-id")
            .and_then(angle_id)
            .or_else(|| message.internet_message_id.as_deref().and_then(angle_id));
        let in_reply_to = header_value(&headers, "in-reply-to").and_then(angle_ids);
        let references = header_value(&headers, "references").and_then(angle_ids);
        let subject = message.subject.unwrap_or_default();
        let text = match message.body {
            Some(body) => {
                let content = body.content.unwrap_or_default();
                if body
                    .content_type
                    .as_deref()
                    .is_some_and(|kind| kind.eq_ignore_ascii_case("html"))
                {
                    html_to_text(&content)
                } else {
                    normalize_text(&content)
                }
            }
            None => String::new(),
        };
        let time = message
            .sent_date_time
            .as_deref()
            .and_then(parse_graph_time)
            .or_else(|| {
                message
                    .received_date_time
                    .as_deref()
                    .and_then(parse_graph_time)
            })
            .unwrap_or(0);
        let from = message
            .from
            .and_then(party_of)
            .unwrap_or_else(|| Party::new(None, ""));
        Ok(Some(Email {
            provider_id: id,
            provider_thread_id: thread,
            message_id,
            in_reply_to,
            references,
            folder,
            from,
            to: parties_of(message.to_recipients),
            cc: parties_of(message.cc_recipients),
            bcc: parties_of(message.bcc_recipients),
            subject,
            text,
            time,
            read: message.is_read.unwrap_or(false),
            attachments,
        }))
    }

    /// Reads the names and sizes of one message's attachments, never their bytes.
    async fn fetch_attachments(&self, message_id: &str) -> Result<Vec<Attachment>, Error> {
        let mut url = format!(
            "{}/attachments?{}",
            self.message_url(message_id, ""),
            query_pairs(&[("$top", "100"), ("$select", "id,name,contentType,size"),])
        );
        let mut attachments = Vec::new();
        loop {
            let response = self
                .graph(Method::GET, &url, &[("Prefer", PREFER_ID)], None)
                .await?;
            if !response.status().is_success() {
                return Ok(attachments);
            }
            let Ok(page) = response.json::<GraphAttachmentPage>().await else {
                return Ok(attachments);
            };
            for item in page.value {
                let Ok(attachment) = serde_json::from_value::<GraphAttachment>(item) else {
                    continue;
                };
                let Some(id) = attachment
                    .id
                    .as_deref()
                    .map(str::trim)
                    .filter(|id| !id.is_empty())
                    .map(str::to_string)
                else {
                    continue;
                };
                let place = serde_json::to_value(AttachmentPlace {
                    message: message_id.to_string(),
                    attachment: id,
                })
                .map(crate::Place)
                .unwrap_or_default();
                attachments.push(Attachment {
                    name: attachment.name.unwrap_or_default(),
                    mime_type: attachment
                        .content_type
                        .filter(|kind| !kind.is_empty())
                        .unwrap_or_else(|| "application/octet-stream".to_string()),
                    size: attachment.size.unwrap_or(0).max(0) as u64,
                    fetch: place,
                });
            }
            match page.next {
                Some(next) => url = next,
                None => break,
            }
        }
        Ok(attachments)
    }
}

/// A batch that carries the place it goes on from and no total.
fn batch_at(
    state: &StoredPlace,
    emails: Vec<Email>,
    gone: Vec<String>,
    more: bool,
) -> Result<Batch, Error> {
    Ok(Batch {
        emails,
        gone,
        place: place_of(state)?,
        more,
        total: None,
    })
}

/// The first delta call for one folder, keeping only emails newer than the cutoff.
fn delta_url(graph: &str, folder_id: &str, cutoff: &str) -> String {
    let filter = format!("receivedDateTime ge {cutoff}");
    format!(
        "{}/me/mailFolders/{}/messages/delta?{}",
        graph,
        encode_segment(folder_id),
        query_pairs(&[
            ("$top", DELTA_PAGE),
            ("$select", DELTA_SELECT),
            ("$filter", filter.as_str()),
        ])
    )
}

/// The provider id of a message in a Graph answer, when it has one.
fn message_id_of(item: &serde_json::Value) -> Option<String> {
    item.get("id")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
}

/// Whether a Graph time is at or after the cutoff time.
fn on_or_after(received: Option<&str>, cutoff: &str) -> bool {
    let (Some(received), Some(cutoff_time)) = (received, parse_graph_time(cutoff)) else {
        return false;
    };
    parse_graph_time(received).is_some_and(|time| time >= cutoff_time)
}

/// The place a mailbox's next fetch goes on from, or starts from when it was not kept.
fn load_place(place: Option<&Place>) -> Result<Option<StoredPlace>, Error> {
    let Some(place) = place else {
        return Ok(None);
    };
    if place.0.is_null() || place.0.as_object().is_some_and(|object| object.is_empty()) {
        return Ok(None);
    }
    let state: StoredPlace =
        serde_json::from_value(place.0.clone()).map_err(|_| Error::PlaceTooOld)?;
    if state.version != VERSION {
        return Err(Error::PlaceTooOld);
    }
    Ok(Some(state))
}

/// The place a mailbox's next fetch goes on from.
fn place_of(state: &StoredPlace) -> Result<Place, Error> {
    serde_json::to_value(state)
        .map(Place)
        .map_err(|_| Error::Other("the mail place could not be kept".to_string()))
}

impl Provider for Outlook {
    fn check(&self) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(self.verify())
    }

    fn changes(&self, place: Option<&Place>) -> BoxFuture<'_, Result<Batch, Error>> {
        let place = place.cloned();
        Box::pin(async move { self.fetch_batches(place.as_ref()).await })
    }

    fn wait(&self, at_most: Duration) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(self.wait_for_change(at_most))
    }

    fn send(&self, email: &Outgoing) -> BoxFuture<'_, Result<Sent, Error>> {
        let email = email.clone();
        Box::pin(async move { self.send_email(&email).await })
    }

    fn trash(&self, ids: &[String]) -> BoxFuture<'_, Result<(), Error>> {
        let ids = ids.to_vec();
        Box::pin(async move { self.move_to_trash(&ids).await })
    }

    fn mark_read(&self, ids: &[String], read: bool) -> BoxFuture<'_, Result<(), Error>> {
        let ids = ids.to_vec();
        Box::pin(async move { self.set_read(&ids, read).await })
    }

    fn attachment(&self, fetch: &Place) -> BoxFuture<'_, Result<Vec<u8>, Error>> {
        let fetch = fetch.clone();
        Box::pin(async move { self.attachment_bytes(&fetch).await })
    }
}

/// The fields of a draft email, as Graph takes them.
fn draft_body(email: &Outgoing) -> serde_json::Value {
    json!({
        "subject": email.subject.as_str(),
        "body": { "contentType": "text", "content": email.text.as_str() },
        "toRecipients": recipients(&email.to),
        "ccRecipients": recipients(&email.cc),
        "bccRecipients": recipients(&email.bcc),
    })
}

/// Recipients as Graph names them.
fn recipients(parties: &[Party]) -> Vec<serde_json::Value> {
    parties
        .iter()
        .map(|party| {
            json!({
                "emailAddress": {
                    "name": party.name.as_deref().unwrap_or(""),
                    "address": party.address,
                }
            })
        })
        .collect()
}

/// Reads the draft's id and conversation from the answer.
fn parse_draft(document: &serde_json::Value) -> Result<Draft, Error> {
    let id = document
        .get("id")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| Error::Other("Microsoft Graph gave no draft id".to_string()))?
        .to_string();
    let thread = document
        .get("conversationId")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| id.clone());
    Ok(Draft { id, thread })
}

/// The type of an attachment, guessed from its name.
fn mime_for(name: &str) -> &'static str {
    let extension = name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "txt" => "text/plain",
        "csv" => "text/csv",
        "html" | "htm" => "text/html",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

/// The query pair encoding of a form body.
fn form_body(pairs: &[(&str, &str)]) -> String {
    query_pairs(pairs)
}

/// The query string of `pairs`, without the question mark.
fn query_pairs(pairs: &[(&str, &str)]) -> String {
    let mut url = reqwest::Url::parse("http://localhost/").expect("a fixed address parses");
    url.query_pairs_mut().extend_pairs(pairs);
    url.query().unwrap_or("").to_string()
}

/// The value of one internet header, compared without care for its case.
fn header_value<'a>(headers: &'a [GraphHeader], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|header| header.name.eq_ignore_ascii_case(name))
        .map(|header| header.value.trim())
        .filter(|value| !value.is_empty())
}

/// One Message-ID in angle brackets.
fn angle_id(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with('<') && trimmed.ends_with('>') {
        Some(trimmed.to_string())
    } else {
        Some(format!("<{trimmed}>"))
    }
}

/// Message-IDs as an In-Reply-To or References header holds them, in angle brackets.
fn angle_ids(text: &str) -> Option<String> {
    let ids: Vec<String> = text
        .split_whitespace()
        .filter(|part| !part.is_empty())
        .map(|part| {
            if part.starts_with('<') && part.ends_with('>') {
                part.to_string()
            } else {
                format!("<{part}>")
            }
        })
        .collect();
    (!ids.is_empty()).then(|| ids.join(" "))
}

fn party_of(recipient: GraphRecipient) -> Option<Party> {
    let email = recipient.email_address?;
    let address = email.address.unwrap_or_default();
    if address.trim().is_empty() {
        return None;
    }
    Some(Party::new(email.name.as_deref(), &address))
}

fn parties_of(recipients: Option<Vec<GraphRecipient>>) -> Vec<Party> {
    recipients
        .unwrap_or_default()
        .into_iter()
        .filter_map(party_of)
        .collect()
}

fn normalize_text(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// The time of a Graph date-time in seconds since 1970 (UTC).
fn parse_graph_time(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.len() < 19 {
        return None;
    }
    if text.as_bytes().get(4) != Some(&b'-')
        || text.as_bytes().get(7) != Some(&b'-')
        || !matches!(text.as_bytes().get(10), Some(b'T' | b't' | b' '))
        || text.as_bytes().get(13) != Some(&b':')
        || text.as_bytes().get(16) != Some(&b':')
    {
        return None;
    }
    let year: i64 = text.get(0..4)?.parse().ok()?;
    let month: u32 = text.get(5..7)?.parse().ok()?;
    let day: u32 = text.get(8..10)?.parse().ok()?;
    let hour: i64 = text.get(11..13)?.parse().ok()?;
    let minute: i64 = text.get(14..16)?.parse().ok()?;
    let second: i64 = text.get(17..19)?.parse().ok()?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    let mut rest = &text[19..];
    if let Some(stripped) = rest.strip_prefix('.') {
        let digits = stripped
            .bytes()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        rest = &stripped[digits..];
    }
    let offset = match rest.as_bytes().first() {
        None | Some(b'Z' | b'z') => 0,
        Some(sign @ (b'+' | b'-')) => {
            let body = &rest[1..];
            let (hours, minutes) = body.split_once(':')?;
            let hours: i64 = hours.parse().ok()?;
            let minutes: i64 = minutes.parse().ok()?;
            let amount = hours * 3600 + minutes * 60;
            if *sign == b'-' { -amount } else { amount }
        }
        _ => return None,
    };
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_from_march = (i64::from(month) + 9) % 12;
    let day_of_year = (153 * month_from_march + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146097 + day_of_era - 719468;
    Some(days * 86400 + hour * 3600 + minute * 60 + second - offset)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graph_times_become_utc_seconds() {
        assert_eq!(parse_graph_time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            parse_graph_time("2026-12-28T09:30:00.1234567Z"),
            Some(1_798_450_200)
        );
        assert_eq!(
            parse_graph_time("2026-12-28T11:30:00+02:00"),
            Some(1_798_450_200)
        );
    }
}
