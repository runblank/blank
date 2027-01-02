//! What the sidebar needs of the workspace.

use crate::store::Store;

impl Store {
    /// How many actions have a time and wait for it, or run.
    pub fn scheduled_count(&self) -> u64 {
        self.scheduled
    }
}
