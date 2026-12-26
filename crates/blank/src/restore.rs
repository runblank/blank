//! Opening a copy of a business on this computer, and fetching one from Cloud.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use blank_client::web::{Fetch, Stop, WebError};
use blank_client::{CallError, Cloud, KeptAccount, Service};
use rand::RngExt;
use rand::distr::Alphanumeric;

/// The file ending of a copy of a business.
pub const COPY_EXT: &str = "blank";

/// How long a download may bring nothing before it stops for good.
const DOWNLOAD_STALL: Duration = Duration::from_secs(15);

/// A problem with fetching or opening a copy, in the words a person reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyProblem {
    /// The download stopped for good.
    DownloadStopped,
    /// There was not enough room on this computer.
    NoRoom,
    /// The copy could not be opened.
    Damaged,
    /// The copy was made by a newer version of Blank.
    Newer,
    /// The service has no copy of the business.
    NoCopy,
}

impl CopyProblem {
    /// The line shown in place of the progress.
    pub fn words(self) -> &'static str {
        match self {
            Self::DownloadStopped => {
                "The download stopped. Check your internet connection, then try again."
            }
            Self::NoRoom => "There isn't enough room on this computer.",
            Self::Damaged => {
                "Blank could not open this copy. Write to support@runblank.com and we'll help."
            }
            Self::Newer => {
                "This copy was made by a newer version of Blank. Update Blank, then open it again."
            }
            Self::NoCopy => {
                "We can't find a copy of your data. Write to support@runblank.com and we'll help."
            }
        }
    }

    /// What the server's code for a copy that did not open means.
    pub fn from_code(code: &str) -> Self {
        match code {
            "newer" => Self::Newer,
            "full" => Self::NoRoom,
            _ => Self::Damaged,
        }
    }
}

/// What the ended page shows while it fetches or opens a copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CopyDisplay {
    /// Nothing is under way; the two buttons show.
    Idle,
    /// The download is under way, with how many bytes are done and in all.
    Loading { done: u64, total: u64 },
    /// The downloaded copy is being opened on this computer.
    Opening,
    /// The copy was saved in Downloads.
    Saved,
    /// The last try did not work.
    Problem(CopyProblem),
}

/// What Settings shows in its `Your data` part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DataState {
    /// The button that opens a copy shows.
    Idle,
    /// A chosen file waits for the person to say yes.
    Asking { file: String },
    /// The chosen copy is being opened.
    Opening,
    /// The last try did not work.
    Problem(CopyProblem),
}

/// Whether `path` names a copy of a business.
pub fn is_copy_file(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case(COPY_EXT))
}

/// The line that says how many megabytes of a download are done.
pub fn downloading_words(done: u64, total: u64) -> String {
    const MB: u64 = 1024 * 1024;
    format!("Downloading your data: {} of {} MB.", done / MB, total / MB)
}

/// The date of a copy from its `made_at`, as the saved file's name shows it.
pub fn copy_date(made_at: &str) -> String {
    let date = made_at.split(['T', ' ', 'Z']).next().unwrap_or("").trim();
    let bytes = date.as_bytes();
    let looks_like_date = bytes.len() >= 10
        && bytes[..4].iter().all(u8::is_ascii_digit)
        && bytes[4] == b'-'
        && bytes[5..7].iter().all(u8::is_ascii_digit)
        && bytes[7] == b'-'
        && bytes[8..10].iter().all(u8::is_ascii_digit);
    if looks_like_date {
        date[..10].to_string()
    } else {
        "copy".to_string()
    }
}

/// Where a copy downloaded from Cloud is saved: `Blank <date>.blank`, with a number
/// after it when that name is taken.
pub fn download_path(downloads: &Path, made_at: &str) -> PathBuf {
    let date = copy_date(made_at);
    let base = format!("Blank {date}");
    let mut candidate = downloads.join(format!("{base}.{COPY_EXT}"));
    let mut number = 2u32;
    while candidate.exists() {
        candidate = downloads.join(format!("{base} {number}.{COPY_EXT}"));
        number += 1;
    }
    candidate
}

/// The person's Downloads folder.
pub fn downloads_folder() -> Option<PathBuf> {
    #[cfg(windows)]
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
    #[cfg(not(windows))]
    let home = std::env::var_os("HOME");
    home.filter(|value| !value.is_empty())
        .map(|home| PathBuf::from(home).join("Downloads"))
}

/// Where a copy fetched from the service is saved.
pub enum CopyTarget {
    /// A temporary file that the opening takes and removes.
    Temporary(PathBuf),
    /// The person's Downloads folder, under a name made from the copy's date.
    Downloads(PathBuf),
}

/// A copy fetched from the service and written whole.
pub struct SavedCopy {
    /// Where the copy is now.
    pub path: PathBuf,
    /// When the copy was made.
    pub made_at: String,
}

/// Asks for the newest copy and downloads it whole to `target`, going on after a break.
pub async fn fetch_newest_copy(
    cloud: Cloud,
    kept: KeptAccount,
    service: Service,
    target: CopyTarget,
    stop: Stop,
    progress: Arc<dyn Fn(u64, u64) + Send + Sync>,
) -> Result<SavedCopy, CopyProblem> {
    let info = cloud
        .copy_kept(&kept, &service)
        .await
        .map_err(call_problem)?;
    let path = match target {
        CopyTarget::Temporary(path) => path,
        CopyTarget::Downloads(folder) => {
            fs::create_dir_all(&folder).map_err(|error| {
                if error.kind() == std::io::ErrorKind::StorageFull {
                    CopyProblem::NoRoom
                } else {
                    CopyProblem::DownloadStopped
                }
            })?;
            download_path(&folder, &info.made_at)
        }
    };
    let total = info.bytes;
    progress(0, total);
    let reporter = progress.clone();
    let fetch = Fetch::new(path.clone(), DOWNLOAD_STALL)
        .stop(stop)
        .progress(move |done, _| reporter(done, total));
    match blank_client::web::fetch_plain(&info.url, fetch).await {
        Ok(_) => Ok(SavedCopy {
            path,
            made_at: info.made_at,
        }),
        Err(error) => Err(web_problem(error)),
    }
}

/// Why asking the service for the newest copy did not work.
fn call_problem(error: CallError) -> CopyProblem {
    match error {
        CallError::NoCopy => CopyProblem::NoCopy,
        _ => CopyProblem::DownloadStopped,
    }
}

/// Why downloading the copy did not finish.
fn web_problem(error: WebError) -> CopyProblem {
    match error {
        WebError::Full => CopyProblem::NoRoom,
        WebError::WrongFile => CopyProblem::Damaged,
        _ => CopyProblem::DownloadStopped,
    }
}

/// What a download of a copy is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadPurpose {
    /// Fetch the copy and open it on this computer.
    OpenOnComputer,
    /// Fetch the copy and save it in Downloads.
    SaveToDownloads,
}

/// A download of a copy under way in a window.
pub struct CopyDownload {
    /// Tells this download from an earlier one in the same window.
    pub id: u64,
    /// What the download is for.
    pub purpose: DownloadPurpose,
    /// Asks the download to stop.
    stop: Stop,
    /// How many bytes are done and in all, as last reported.
    progress: Arc<Mutex<(u64, u64)>>,
}

impl CopyDownload {
    /// Starts a new download of a copy for `purpose`.
    pub fn new(id: u64, purpose: DownloadPurpose) -> CopyDownload {
        CopyDownload {
            id,
            purpose,
            stop: Stop::new(),
            progress: Arc::new(Mutex::new((0, 0))),
        }
    }

    /// Asks the download to stop.
    pub fn cancel(&self) {
        self.stop.stop();
    }

    /// A handle that asks the download to stop.
    pub fn stopper(&self) -> Stop {
        self.stop.clone()
    }

    /// How many bytes are done and in all, as last reported.
    pub fn progress(&self) -> (u64, u64) {
        *self
            .progress
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// What hears how far the download is.
    pub fn reporter(&self) -> Arc<dyn Fn(u64, u64) + Send + Sync> {
        let progress = self.progress.clone();
        Arc::new(move |done, total| {
            *progress
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = (done, total);
        })
    }
}

/// A fresh id for one wish to open a copy.
pub fn new_wish() -> String {
    rand::rng()
        .sample_iter(&Alphanumeric)
        .take(32)
        .map(char::from)
        .collect()
}

/// Where a temporary copy is downloaded before it opens, beside the workspace folder.
pub fn temp_copy_path(workspace_folder: Option<&Path>) -> PathBuf {
    let parent = workspace_folder
        .and_then(Path::parent)
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(std::env::temp_dir);
    let suffix: String = rand::rng()
        .sample_iter(&Alphanumeric)
        .take(16)
        .map(char::from)
        .collect();
    parent.join(format!(".blank-copy-{suffix}.{COPY_EXT}"))
}
