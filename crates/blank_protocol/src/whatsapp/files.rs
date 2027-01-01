//! Files of messages, handed over in parts.

use blank_whatsapp::FileRef;
use serde::{Deserialize, Serialize};

/// The most bytes one part of a file holds.
pub const MOST_PART_BYTES: u64 = 1024 * 1024;

/// Asks for a part of a file.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileOf {
    /// Where it lies in the workspace's files folder.
    pub path: String,
    /// How many bytes to leave out before the first one.
    #[serde(default)]
    pub from: u64,
}

/// A part of a file. It has no `Debug`, so that the bytes are never printed by accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilePart {
    /// The bytes, base64 encoded.
    pub bytes: String,
    /// How many bytes the whole file has.
    pub size: u64,
}

/// Hands over the next part of a file.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilePut {
    /// The file the part belongs to, as the answer to its first part named it.
    #[serde(default)]
    pub upload: Option<String>,
    /// What the file is called on the person's computer.
    pub name: String,
    /// The bytes, base64 encoded.
    pub bytes: String,
    /// This is the last part.
    pub last: bool,
}

/// A part was taken.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileTaken {
    pub upload: String,
    /// The file as messages and templates name it, once its last part is there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<FileRef>,
}
