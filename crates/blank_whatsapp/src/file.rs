//! Files in messages and templates, and what stands at the top of a message.

use serde::{Deserialize, Serialize};

use crate::Location;

/// One file of a message.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRef {
    /// Where it lies in the workspace's files folder. Missing until Blank has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Meta's id of it, until Blank has it. Only the files of a flow's answers have one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_meta: Option<String>,
    pub name: String,
    pub mime: String,
    /// In bytes.
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
}

/// What stands at the top of a message. A file is missing while nobody has chosen one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Header {
    #[default]
    None,
    Text {
        text: String,
    },
    Image {
        file: Option<FileRef>,
    },
    Video {
        file: Option<FileRef>,
    },
    /// A short video that plays by itself.
    Gif {
        file: Option<FileRef>,
    },
    Document {
        file: Option<FileRef>,
    },
    /// A place that is given when the message is sent.
    Location {
        place: Option<Location>,
    },
}

impl Header {
    /// The file at the top, when there is one.
    pub fn file(&self) -> Option<&FileRef> {
        match self {
            Header::Image { file }
            | Header::Video { file }
            | Header::Gif { file }
            | Header::Document { file } => file.as_ref(),
            Header::None | Header::Text { .. } | Header::Location { .. } => None,
        }
    }

    /// The same file, to put another in its place.
    pub fn file_mut(&mut self) -> Option<&mut FileRef> {
        match self {
            Header::Image { file }
            | Header::Video { file }
            | Header::Gif { file }
            | Header::Document { file } => file.as_mut(),
            Header::None | Header::Text { .. } | Header::Location { .. } => None,
        }
    }
}
