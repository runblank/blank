//! What the calls for pages are asked with and what they answer.

use blank_core::{Page, PageSummary};
use serde::{Deserialize, Serialize};

/// The workspace's pages, lowest `order` first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pages {
    /// Every page the workspace has, lowest `order` first.
    #[serde(default)]
    pub pages: Vec<PageSummary>,
}

/// Which page to read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageRef {
    /// The id of the page: the part after `page_` in its function's name.
    pub page: String,
}

/// One page of blocks. `None` when there is no such page or it could not be read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageFound {
    #[serde(default)]
    pub page: Option<Page>,
}
