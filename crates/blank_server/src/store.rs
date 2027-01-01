//! Talking to the service and the store that holds a machine's copies.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use serde::Deserialize;
use tokio::sync::Notify;

/// How long one request may stand still before it counts as failed.
pub(crate) const REQUEST_WAIT: Duration = Duration::from_secs(60);

/// Tells work that is under way to stop.
#[derive(Clone, Default)]
pub(crate) struct Stop(Arc<StopInner>);

#[derive(Default)]
struct StopInner {
    stopped: AtomicBool,
    wake: Notify,
}

impl Stop {
    /// A fresh stop that has not been told to stop.
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Tells work that is under way to stop.
    pub(crate) fn stop(&self) {
        self.0.stopped.store(true, Ordering::SeqCst);
        self.0.wake.notify_waiters();
    }

    /// Whether it was told to stop.
    pub(crate) fn is_stopped(&self) -> bool {
        self.0.stopped.load(Ordering::SeqCst)
    }

    /// Waits until it is told to stop, and returns at once when it already was.
    pub(crate) async fn wait(&self) {
        if self.is_stopped() {
            return;
        }
        let woken = self.0.wake.notified();
        if self.is_stopped() {
            return;
        }
        woken.await;
    }
}

/// Why a request to the service or the store did not give what it should.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StoreError {
    /// The work was told to stop.
    Stopped,
    /// The service or store could not be reached.
    Unreachable,
    /// A request stood still for too long.
    TimedOut,
    /// The service or store answered and refused.
    Refused,
    /// The answer did not have the promised shape.
    BadAnswer,
    /// The service no longer has the upload under way.
    UploadGone,
    /// A part could not be sent.
    PartFailed,
    /// The copy file could not be read or written on this computer.
    Local,
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Stopped => "the work was stopped",
            Self::Unreachable => "the service could not be reached",
            Self::TimedOut => "the service took too long to answer",
            Self::Refused => "the service refused the request",
            Self::BadAnswer => "the service answered something unexpected",
            Self::UploadGone => "the upload was no longer there",
            Self::PartFailed => "a part of the copy could not be sent",
            Self::Local => "the copy file could not be read or written",
        })
    }
}

/// A request that failed for now and may be tried again.
pub(crate) fn again(error: StoreError) -> bool {
    matches!(
        error,
        StoreError::Unreachable | StoreError::Refused | StoreError::BadAnswer
    )
}

/// Waits a little before trying again, giving up when told to stop.
pub(crate) async fn pause(stop: &Stop, wait: Duration) -> Result<(), StoreError> {
    tokio::select! {
        _ = stop.wait() => Err(StoreError::Stopped),
        () = tokio::time::sleep(wait) => Ok(()),
    }
}

/// Whether an address may be spoken to: HTTPS, or loopback HTTP for a stand-in.
pub(crate) fn allowed_address(address: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(address) else {
        return false;
    };
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    match url.scheme() {
        "https" => true,
        "http" => {
            matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "::1"))
                && url.port().is_some()
        }
        _ => false,
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// The client for one machine's service, with the file its secret lives in.
pub(crate) struct Store {
    address: String,
    secret_file: PathBuf,
    http: reqwest::Client,
}

impl Store {
    /// A client for the service at `address`, whose secret is in `secret_file`.
    pub(crate) fn new(address: String, secret_file: PathBuf) -> Store {
        let http = reqwest::Client::builder()
            .timeout(REQUEST_WAIT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_default();
        Store {
            address,
            secret_file,
            http,
        }
    }

    /// The machine's own secret, read fresh from its file.
    fn secret(&self) -> Result<String, StoreError> {
        let secret = fs::read_to_string(&self.secret_file).map_err(|_| StoreError::Refused)?;
        let secret = secret.trim().to_string();
        if secret.is_empty() {
            return Err(StoreError::Refused);
        }
        Ok(secret)
    }

    /// One service address, when the service may be spoken to there.
    fn url(&self, path: &str) -> Result<String, StoreError> {
        let url = format!("{}{}", self.address.trim_end_matches('/'), path);
        if !blank_account::allowed(&url) {
            return Err(StoreError::Refused);
        }
        Ok(url)
    }

    /// Sends a request, giving up when told to stop or when it stands still too long.
    async fn send(
        &self,
        stop: &Stop,
        request: reqwest::RequestBuilder,
    ) -> Result<reqwest::Response, StoreError> {
        tokio::select! {
            _ = stop.wait() => Err(StoreError::Stopped),
            result = request.send() => result.map_err(|error| {
                if error.is_timeout() {
                    StoreError::TimedOut
                } else {
                    StoreError::Unreachable
                }
            }),
        }
    }

    /// Reads a response body, giving up when told to stop.
    async fn body(&self, stop: &Stop, response: reqwest::Response) -> Result<Vec<u8>, StoreError> {
        tokio::select! {
            _ = stop.wait() => Err(StoreError::Stopped),
            result = response.bytes() => result.map(|bytes| bytes.to_vec()).map_err(|error| {
                if error.is_timeout() {
                    StoreError::TimedOut
                } else {
                    StoreError::Unreachable
                }
            }),
        }
    }

    /// Asks the service for one thing that is no copy. Gives its status, and what it says
    /// when that can be read.
    pub(crate) async fn ask(
        &self,
        stop: &Stop,
        method: reqwest::Method,
        path: &str,
        with: Option<&serde_json::Value>,
    ) -> Result<(u16, serde_json::Value), StoreError> {
        let mut request = self
            .http
            .request(method, self.url(path)?)
            .bearer_auth(self.secret()?);
        if let Some(with) = with {
            request = request.json(with);
        }
        let response = self.send(stop, request).await?;
        let status = response.status().as_u16();
        let bytes = self.body(stop, response).await?;
        Ok((status, serde_json::from_slice(&bytes).unwrap_or_default()))
    }

    /// The copies the store holds, newest first.
    pub(crate) async fn list(&self, stop: &Stop) -> Result<Vec<CopyInfo>, StoreError> {
        #[derive(Deserialize)]
        struct Listed {
            copies: Vec<ListedCopy>,
        }
        #[derive(Deserialize)]
        struct ListedCopy {
            copy: String,
            made_at: String,
            bytes: u64,
            sha256: String,
        }
        let secret = self.secret()?;
        let url = self.url("/v1/machine/copies")?;
        let response = self
            .send(stop, self.http.get(url).bearer_auth(secret))
            .await?;
        if !response.status().is_success() {
            return Err(StoreError::Refused);
        }
        let bytes = self.body(stop, response).await?;
        let listed: Listed = serde_json::from_slice(&bytes).map_err(|_| StoreError::BadAnswer)?;
        Ok(listed
            .copies
            .into_iter()
            .map(|copy| CopyInfo {
                copy: copy.copy,
                made_at: copy.made_at,
                bytes: copy.bytes,
                sha256: copy.sha256,
            })
            .collect())
    }

    /// Asks where to download one copy, and what it should hold.
    pub(crate) async fn download_link(
        &self,
        stop: &Stop,
        copy: &str,
    ) -> Result<DownloadLink, StoreError> {
        if !valid_id(copy) {
            return Err(StoreError::BadAnswer);
        }
        #[derive(Deserialize)]
        struct Link {
            url: String,
            bytes: u64,
            sha256: String,
        }
        let secret = self.secret()?;
        let url = self.url(&format!("/v1/machine/copies/{copy}/download"))?;
        let response = self
            .send(stop, self.http.post(url).bearer_auth(secret))
            .await?;
        if !response.status().is_success() {
            return Err(StoreError::Refused);
        }
        let bytes = self.body(stop, response).await?;
        let link: Link = serde_json::from_slice(&bytes).map_err(|_| StoreError::BadAnswer)?;
        if !allowed_address(&link.url) {
            return Err(StoreError::BadAnswer);
        }
        Ok(DownloadLink {
            url: link.url,
            bytes: link.bytes,
            sha256: link.sha256,
        })
    }
}

/// One copy the store holds, as the service lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CopyInfo {
    /// The copy's id.
    pub copy: String,
    /// When it was made, in UTC.
    pub made_at: String,
    /// How many bytes the copy file has.
    pub bytes: u64,
    /// The SHA-256 of the copy file, in hex.
    pub sha256: String,
}

/// What a machine uploads as one copy.
pub(crate) struct UploadInfo {
    /// How many bytes the copy file has.
    pub bytes: u64,
    /// The SHA-256 of the copy file, in hex.
    pub sha256: String,
    /// When it was made, in UTC.
    pub made_at: String,
}

/// Where to download a copy and what it should hold.
pub(crate) struct DownloadLink {
    /// The address of the copy on the store.
    pub url: String,
    /// How many bytes it has.
    pub bytes: u64,
    /// The SHA-256 it should have, in hex.
    pub sha256: String,
}

/// An upload the service has begun.
struct NewUpload {
    copy: String,
    part_bytes: u64,
    parts: Vec<String>,
}

impl Store {
    /// Begins an upload of a copy of `bytes` bytes.
    async fn new_copy(&self, stop: &Stop, info: &UploadInfo) -> Result<NewUpload, StoreError> {
        #[derive(Deserialize)]
        struct Begun {
            copy: String,
            part_bytes: u64,
            parts: Vec<String>,
        }
        let secret = self.secret()?;
        let url = self.url("/v1/machine/copies")?;
        let response = self
            .send(
                stop,
                self.http
                    .post(url)
                    .bearer_auth(secret)
                    .json(&serde_json::json!({
                        "bytes": info.bytes,
                        "sha256": info.sha256,
                        "made_at": info.made_at,
                    })),
            )
            .await?;
        if !response.status().is_success() {
            return Err(StoreError::Refused);
        }
        let bytes = self.body(stop, response).await?;
        let begun: Begun = serde_json::from_slice(&bytes).map_err(|_| StoreError::BadAnswer)?;
        let expected = if begun.part_bytes == 0 {
            return Err(StoreError::BadAnswer);
        } else {
            info.bytes.div_ceil(begun.part_bytes) as usize
        };
        if !valid_id(&begun.copy)
            || begun.parts.len() != expected
            || begun.parts.iter().any(|url| !allowed_address(url))
        {
            return Err(StoreError::BadAnswer);
        }
        Ok(NewUpload {
            copy: begun.copy,
            part_bytes: begun.part_bytes,
            parts: begun.parts,
        })
    }

    /// Sends one part to its store address and answers the ETag it gave.
    async fn put_part(&self, stop: &Stop, url: &str, bytes: Vec<u8>) -> Result<String, StoreError> {
        if !allowed_address(url) {
            return Err(StoreError::UploadGone);
        }
        let length = bytes.len();
        let response = self
            .send(
                stop,
                self.http
                    .put(url)
                    .header(reqwest::header::CONTENT_LENGTH, length)
                    .body(bytes),
            )
            .await?;
        let status = response.status().as_u16();
        if matches!(status, 403 | 404 | 410) {
            return Err(StoreError::UploadGone);
        }
        if !response.status().is_success() {
            return Err(StoreError::PartFailed);
        }
        response
            .headers()
            .get(reqwest::header::ETAG)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
            .ok_or(StoreError::PartFailed)
    }

    /// Says every part of an upload is in the store.
    async fn mark_done(&self, stop: &Stop, copy: &str, etags: &[String]) -> Result<(), StoreError> {
        if !valid_id(copy) {
            return Err(StoreError::UploadGone);
        }
        let secret = self.secret()?;
        let url = self.url(&format!("/v1/machine/copies/{copy}/done"))?;
        let response = self
            .send(
                stop,
                self.http
                    .post(url)
                    .bearer_auth(secret)
                    .json(&serde_json::json!({ "etags": etags })),
            )
            .await?;
        let status = response.status().as_u16();
        if response.status().is_success() {
            Ok(())
        } else if matches!(status, 404 | 422) {
            Err(StoreError::UploadGone)
        } else {
            Err(StoreError::Refused)
        }
    }

    /// Begins an upload, trying a few times when the service is not answering right.
    async fn start_upload(&self, stop: &Stop, info: &UploadInfo) -> Result<NewUpload, StoreError> {
        let mut failures = 0u32;
        loop {
            match self.new_copy(stop, info).await {
                Ok(begun) => return Ok(begun),
                Err(error @ (StoreError::Stopped | StoreError::TimedOut | StoreError::Local)) => {
                    return Err(error);
                }
                Err(error) if failures < 3 && again(error) => {
                    failures += 1;
                    pause(stop, Duration::from_millis(200 << failures)).await?;
                }
                Err(error) => return Err(error),
            }
        }
    }

    /// Sends a copy file to the store and answers the copy the service now lists. A part
    /// that fails is sent again, and an upload the service lost is begun again from the
    /// start a few times.
    pub(crate) async fn upload(
        &self,
        stop: &Stop,
        path: &Path,
        info: &UploadInfo,
    ) -> Result<CopyInfo, StoreError> {
        let mut last = StoreError::Refused;
        for whole in 0..4u32 {
            if stop.is_stopped() {
                return Err(StoreError::Stopped);
            }
            match self.upload_once(stop, path, info).await {
                Ok(copy) => return Ok(copy),
                Err(error @ (StoreError::Stopped | StoreError::TimedOut | StoreError::Local)) => {
                    return Err(error);
                }
                Err(error) => {
                    last = error;
                    if whole < 3 {
                        pause(stop, Duration::from_millis(200 << (whole + 1))).await?;
                    }
                }
            }
        }
        Err(last)
    }

    /// Sends every part of one upload and says it is done. It checks the list when the
    /// answer to done is lost, before it calls the upload lost.
    async fn upload_once(
        &self,
        stop: &Stop,
        path: &Path,
        info: &UploadInfo,
    ) -> Result<CopyInfo, StoreError> {
        let begun = self.start_upload(stop, info).await?;
        let mut etags = Vec::with_capacity(begun.parts.len());
        for (index, url) in begun.parts.iter().enumerate() {
            let start = index as u64 * begun.part_bytes;
            let length = info.bytes.saturating_sub(start).min(begun.part_bytes);
            if length == 0 {
                return Err(StoreError::BadAnswer);
            }
            let mut failures = 0u32;
            let etag = loop {
                let bytes = read_part(path.to_path_buf(), start, length, stop.clone()).await?;
                match self.put_part(stop, url, bytes).await {
                    Ok(etag) => break etag,
                    Err(error @ (StoreError::Stopped | StoreError::TimedOut)) => {
                        return Err(error);
                    }
                    Err(StoreError::UploadGone) => return Err(StoreError::UploadGone),
                    Err(error) => {
                        if failures >= 3 {
                            return Err(error);
                        }
                        failures += 1;
                        pause(stop, Duration::from_millis(200 << failures)).await?;
                    }
                }
            };
            etags.push(etag);
        }
        let made = CopyInfo {
            copy: begun.copy.clone(),
            made_at: info.made_at.clone(),
            bytes: info.bytes,
            sha256: info.sha256.clone(),
        };
        let mut lost = 0u32;
        loop {
            let failed = match self.mark_done(stop, &begun.copy, &etags).await {
                Ok(()) => return Ok(made),
                Err(error @ (StoreError::Stopped | StoreError::TimedOut)) => return Err(error),
                Err(error) => error,
            };
            let listed = self.list(stop).await;
            match listed {
                Ok(copies) if copies.iter().any(|copy| copy.copy == begun.copy) => {
                    return Ok(made);
                }
                Ok(_) if failed == StoreError::UploadGone => {
                    return Err(StoreError::UploadGone);
                }
                Ok(_) => {
                    if lost >= 2 {
                        return Err(failed);
                    }
                }
                Err(error @ (StoreError::Stopped | StoreError::TimedOut)) => {
                    return Err(error);
                }
                Err(_) => {
                    if lost >= 2 {
                        return Err(failed);
                    }
                }
            }
            lost += 1;
            pause(stop, Duration::from_millis(200 << lost)).await?;
        }
    }
}

/// Reads one part of a copy file into memory.
async fn read_part(
    path: PathBuf,
    start: u64,
    length: u64,
    stop: Stop,
) -> Result<Vec<u8>, StoreError> {
    tokio::task::spawn_blocking(move || {
        use std::io::{Read, Seek, SeekFrom};
        if stop.is_stopped() {
            return Err(StoreError::Stopped);
        }
        let mut file = fs::File::open(&path).map_err(|_| StoreError::Local)?;
        file.seek(SeekFrom::Start(start))
            .map_err(|_| StoreError::Local)?;
        let mut bytes = vec![0u8; length as usize];
        file.read_exact(&mut bytes).map_err(|_| StoreError::Local)?;
        Ok(bytes)
    })
    .await
    .map_err(|_| StoreError::Local)?
}
