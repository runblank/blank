//! Templates and Meta: how one is written for its review, how Meta lists it, and how it stands
//! there.

mod from_meta;
mod special;
mod state;
#[cfg(test)]
mod tests;
mod to_meta;

pub use from_meta::TemplateAtMeta;
pub use state::{ARCHIVED_FOR, MOST_EDITS, NAME_TAKEN_FOR, TemplateState, editable_again};
pub use to_meta::TemplateIds;
