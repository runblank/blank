//! Where this computer opens its business: here, on this computer, or on Cloud.

use std::{io::Write, path::Path, time::Instant};

use blank_client::{Cloud, KeptAccount, Line, Me, Role};
use blank_core::parse_json;
use gpui::Task;

/// The file in a workspace's folder that says where this computer opens its business.
const CLOUD_FILE: &str = "cloud.json";

/// The workspace this computer opens on Cloud and the account's role there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloudWorkspace {
    /// The workspace's id, such as `w_0123456789abcdefghij`.
    pub id: String,
    /// What this account may do in the workspace.
    pub role: Role,
}

/// Where this computer opens its business.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Home {
    /// Here, on this computer, as the free app opens it.
    Local,
    /// With Cloud. `None` means this computer is used with Cloud and nobody is signed in.
    Cloud(Option<CloudWorkspace>),
}

/// Reads where this computer opens its business from `folder`. A missing file means here on
/// this computer. A file that cannot be read means used with Cloud and nobody signed in, so
/// an old copy of a business that moved is never opened in its place.
pub fn read(folder: &Path) -> Home {
    let path = folder.join(CLOUD_FILE);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Home::Local,
        Err(_) => {
            tracing::warn!("cloud.json could not be read");
            return Home::Cloud(None);
        }
    };
    match parse_home(&text) {
        Some(home) => home,
        None => {
            tracing::warn!("cloud.json could not be read");
            Home::Cloud(None)
        }
    }
}

/// Reads the JSON text of `cloud.json`, or `None` when it is not the shape the file has.
fn parse_home(text: &str) -> Option<Home> {
    let document = parse_json(text)?;
    let workspace = document.as_object()?.get("workspace")?;
    if workspace.is_null() {
        return Some(Home::Cloud(None));
    }
    let fields = workspace.as_object()?;
    let id = fields.get("id")?.as_str().filter(|id| !id.is_empty())?;
    let role = match fields.get("role")?.as_str()? {
        "admin" => Role::Admin,
        "member" => Role::Member,
        _ => return None,
    };
    Some(Home::Cloud(Some(CloudWorkspace {
        id: id.to_string(),
        role,
    })))
}

/// Keeps in `folder` that this computer opens Cloud, in `workspace`, or with nobody signed in
/// when `workspace` is `None`. The file is written whole, privately, beside its place and
/// then moved into place.
pub fn remember(folder: &Path, workspace: Option<&CloudWorkspace>) -> std::io::Result<()> {
    let written = match workspace {
        Some(workspace) => {
            let role = match workspace.role {
                Role::Admin => "admin",
                Role::Member => "member",
            };
            format!(
                "{{\"workspace\":{{\"id\":{},\"role\":\"{role}\"}}}}",
                json_string(&workspace.id)
            )
        }
        None => "{\"workspace\":null}".to_string(),
    };
    write_whole(&folder.join(CLOUD_FILE), written.as_bytes())
}

/// Removes `cloud.json` from `folder`, so this computer opens its own workspace again.
pub fn forget(folder: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(folder.join(CLOUD_FILE)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// `text` quoted as a JSON string.
fn json_string(text: &str) -> String {
    let mut quoted = String::with_capacity(text.len() + 2);
    quoted.push('"');
    for character in text.chars() {
        match character {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\t' => quoted.push_str("\\t"),
            control if control < ' ' => {
                quoted.push_str(&format!("\\u{:04x}", u32::from(control)));
            }
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    quoted
}

/// Writes `bytes` to `path` whole, through a private file beside it and a rename.
pub fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let folder = path
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(CLOUD_FILE);
    std::fs::create_dir_all(folder)?;
    let temp = folder.join(format!(".{name}.{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&temp);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let written = (|| {
        let mut file = options.open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        std::fs::rename(&temp, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written
}

/// Why a business on Cloud ended for good.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndedReason {
    /// The account no longer has a seat in this workspace.
    NoSeat,
    /// The workspace is closed, and this account is a teammate.
    ClosedTeammate,
    /// The workspace is closed, and this account is its owner.
    ClosedOwner,
    /// The machine speaks a newer version of Blank.
    OtherVersion,
}

/// What the top bar says while the line to a Cloud machine is down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloudNotice {
    /// The line has been down for a few seconds.
    Reconnecting,
    /// The line has been down long enough to say that Blank keeps trying.
    NoConnection,
}

/// What a window shows while its Cloud workspace was never open yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloudOpening {
    /// The line has not opened for eight seconds and the service has not said the machine is
    /// still starting.
    Unreachable,
    /// The service says the machine is still starting.
    Starting,
}

/// What the passes a line asks for tell the store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PassNote {
    /// The service says the machine is still starting.
    Starting,
    /// The service gave another answer.
    Other,
}

/// Passes that also tell a listener what the Cloud service answered.
pub struct NoticedPasses {
    /// The passes the line opens with.
    inner: blank_client::CloudPasses,
    /// Tells the listener each change.
    notes: std::sync::mpsc::Sender<PassNote>,
}

impl NoticedPasses {
    /// Gives passes from `inner` and sends each note to `notes`.
    pub fn new(inner: blank_client::CloudPasses, notes: std::sync::mpsc::Sender<PassNote>) -> Self {
        Self { inner, notes }
    }
}

impl blank_client::Passes for NoticedPasses {
    fn next(
        &mut self,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = blank_client::PassAnswer> + Send + '_>>
    {
        Box::pin(async move {
            let answer = self.inner.next().await;
            let note = match answer {
                blank_client::PassAnswer::Starting { .. } => PassNote::Starting,
                _ => PassNote::Other,
            };
            self.notes.send(note).ok();
            answer
        })
    }
}

/// What a store holds about Cloud: where this computer opens its business, the account it
/// keeps, the line to its machine and the answers it last got from the service.
pub struct CloudState {
    /// Where this computer opens its business.
    pub home: Home,
    /// The client for Blank's Cloud service.
    pub service: Cloud,
    /// The workspace on Cloud this computer opens, when it opens one.
    pub workspace: Option<CloudWorkspace>,
    /// The account this computer keeps while its business is on Cloud.
    pub kept: Option<KeptAccount>,
    /// The line to the Cloud machine, while one is wanted.
    pub line: Option<Line>,
    /// Takes what the line tells the store. Dropping it stops following the line.
    pub line_updates: Option<Task<()>>,
    /// Takes notes from the passes the line asks for.
    pub line_notes: Option<Task<()>>,
    /// Counts lines started, so notes and timers from an older one are ignored.
    pub line_epoch: u64,
    /// Whether the line has been open since it was started.
    pub line_ever_open: bool,
    /// When a line that never opened began waiting.
    pub line_trying_since: Option<Instant>,
    /// Whether the service last said the machine is still starting.
    pub line_starting: bool,
    /// When the open line broke off and has not come back.
    pub line_down_since: Option<Instant>,
    /// Why the business on Cloud ended for good, when it did.
    pub ended: Option<EndedReason>,
    /// Whether moving to Cloud or back is under way.
    pub switching: bool,
    /// A request for prices is under way.
    pub asking_prices: bool,
    /// A request for what `me` says is under way.
    pub asking_me: bool,
    /// When the last answer to `me` came.
    pub me_at: Option<Instant>,
    /// What `me` last said.
    pub me_answer: Option<Me>,
    /// The prices for Cloud, when they are known.
    pub prices: Option<crate::plan::Prices>,
}

impl CloudState {
    /// The state before anything about Cloud is asked or read.
    pub fn new() -> Self {
        Self {
            home: Home::Local,
            service: Cloud::new(),
            workspace: None,
            kept: None,
            line: None,
            line_updates: None,
            line_notes: None,
            line_epoch: 0,
            line_ever_open: false,
            line_trying_since: None,
            line_starting: false,
            line_down_since: None,
            ended: None,
            switching: false,
            asking_prices: false,
            asking_me: false,
            me_at: None,
            me_answer: None,
            prices: None,
        }
    }
}

impl Default for CloudState {
    fn default() -> Self {
        Self::new()
    }
}
