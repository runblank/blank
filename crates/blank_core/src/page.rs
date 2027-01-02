//! The pages a workspace has: screens of blocks named in the sidebar.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Block;
use crate::block::BlockLayout;

/// The most rows a page keeps, a guard against a runaway page.
const MOST_ROWS: usize = 40;
/// The most blocks a row of a page keeps, a guard against a runaway page.
const MOST_BLOCKS: usize = 12;

/// One page as the sidebar shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageSummary {
    /// The id of the page: the part after `page_` in its function's name.
    pub id: String,
    /// The name people see.
    pub name: String,
    /// The group it stands under in the sidebar. `None` when it has none.
    #[serde(default)]
    pub group: Option<String>,
    /// Its place in the sidebar, lowest first. `None` when its comment gives none.
    #[serde(default)]
    pub order: Option<i64>,
}

/// One page, as rows of blocks side by side.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    /// Up to forty rows of up to twelve blocks each. May be empty when every block
    /// could not be read.
    #[serde(default)]
    pub rows: Vec<Vec<Block>>,
    /// Each block's layout, in the same shape as `rows`. Empty when none was read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layout: Vec<Vec<BlockLayout>>,
}

impl Page {
    /// Builds a page from what the workspace's own function returned, read leniently. A
    /// block that cannot be read is left out, and a row left with no block is dropped.
    /// `None` when it is not an object with a list of `"rows"`.
    pub fn from_json(built: &str) -> Option<Page> {
        let built: Value = serde_json::from_str(built).ok()?;
        let object = built.as_object()?;
        let rows = object.get("rows")?.as_array()?;
        let mut page_rows = Vec::new();
        let mut page_layout = Vec::new();
        for row in rows.iter().take(MOST_ROWS) {
            let Some(row) = row.as_array() else {
                continue;
            };
            let mut blocks = Vec::new();
            let mut layouts = Vec::new();
            for value in row.iter().take(MOST_BLOCKS) {
                if let Some(block) = Block::from_value(value) {
                    blocks.push(block);
                    layouts.push(BlockLayout::from_value(value));
                }
            }
            if !blocks.is_empty() {
                page_rows.push(blocks);
                page_layout.push(layouts);
            }
        }
        Some(Page {
            rows: page_rows,
            layout: page_layout,
        })
    }

    /// The layout of the block at `row` and `block`, when the page carries one.
    pub fn layout_of(&self, row: usize, block: usize) -> Option<&BlockLayout> {
        self.layout.get(row)?.get(block)
    }

    /// Drops every link on the page to a list that is not in `lists` or a sheet of a kind
    /// that is not in `sheets`.
    pub fn keep_links_to(&mut self, sheets: &[String], lists: &[String]) {
        for block in self.rows.iter_mut().flatten() {
            block.keep_links_to(sheets, lists);
        }
    }
}
