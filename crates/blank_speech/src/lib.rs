//! Turning speech into words on this computer, and keeping the language packs it needs.

pub mod packs;

pub use packs::{Language, Pack, all_codes, language_name, pack_for, packs};
