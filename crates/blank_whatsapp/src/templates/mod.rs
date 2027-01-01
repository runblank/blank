//! Templates and Meta: how one is written for its review, and how it stands there.

mod special;
mod state;
mod to_meta;

pub use state::{ARCHIVED_FOR, MOST_EDITS, NAME_TAKEN_FOR, TemplateState, editable_again};
pub use to_meta::TemplateIds;
