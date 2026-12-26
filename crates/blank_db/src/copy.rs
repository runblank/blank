use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The copy format this Blank writes and reads.
pub const COPY_FORMAT: u32 = 1;

/// What a copy says about the workspace it holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopyManifest {
    /// The format of the copy file.
    pub format: u32,
    /// The Blank version that made the copy.
    pub made_by: String,
    /// When the copy was made, in UTC.
    pub made_at: String,
    /// The time zone the workspace used when the copy was made.
    pub time_zone: String,
    /// The PostgreSQL release the database was dumped from.
    pub postgres: String,
    /// How many rows each table of the workspace has.
    pub tables: BTreeMap<String, i64>,
    /// How many files the workspace has and how many bytes they take.
    pub files: CopyFiles,
}

/// The number and total size of the files in a copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopyFiles {
    /// How many files there are.
    pub count: u64,
    /// How many bytes they take together.
    pub bytes: u64,
}

/// How a copy or a bring-back is going.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyProgress {
    /// The lists and rules: the roles, the database and its records.
    Records,
    /// The workspace's files, this many done of this many.
    Files { done: u64, total: u64 },
    /// Checking that a brought-back workspace matches its copy.
    Checking,
}

/// A way to ask a copy or a bring-back to stop.
#[derive(Clone, Default)]
pub struct CopyStop(Arc<AtomicBool>);

impl CopyStop {
    /// A fresh stop that has not been told to stop.
    pub fn new() -> Self {
        Self::default()
    }

    /// Asks the copy or bring-back to stop.
    pub fn stop(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    /// Whether it was asked to stop.
    pub fn is_stopped(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// What went wrong with a copy, a manifest or a bring-back.
#[derive(Debug)]
pub enum CopyError {
    /// The copy is in a newer format than this Blank reads.
    NewerFormat { found: u32, supported: u32 },
    /// The copy was made by a newer Blank with SQL this one does not have.
    NewerBlank { made_by: String, this: &'static str },
    /// The file is damaged, cut short, or not a copy file.
    BadCopy(String),
    /// An entry of the copy is not safe to name a file with.
    UnsafeEntry(String),
    /// The copy holds more than the caller allows.
    TooLarge { limit: u64 },
    /// The caller asked to stop.
    Stopped,
    /// The workspace folder already holds something.
    NotEmpty(PathBuf),
    /// What came back does not match the copy.
    Mismatch(String),
    /// A program or the database failed.
    Failed(String),
}

impl fmt::Display for CopyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NewerFormat { found, supported } => write!(
                f,
                "this copy is in format {found}, newer than the format {supported} this Blank reads"
            ),
            Self::NewerBlank { made_by, this } => write!(
                f,
                "this copy was made by Blank {made_by}, newer than this Blank {this} with SQL it does not have"
            ),
            Self::BadCopy(why) => write!(f, "this copy is not whole: {why}"),
            Self::UnsafeEntry(name) => write!(f, "this copy entry is refused: {name}"),
            Self::TooLarge { limit } => {
                write!(
                    f,
                    "this copy unpacks to more than the allowed {limit} bytes"
                )
            }
            Self::Stopped => write!(f, "the copy was stopped"),
            Self::NotEmpty(path) => {
                write!(f, "the workspace folder {} is not empty", path.display())
            }
            Self::Mismatch(why) => write!(f, "what came back does not match the copy: {why}"),
            Self::Failed(why) => write!(f, "the copy failed: {why}"),
        }
    }
}

impl std::error::Error for CopyError {}
