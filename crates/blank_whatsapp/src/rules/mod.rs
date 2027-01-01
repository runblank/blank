//! What Meta allows, with the words of each refusal. A form asks here while somebody types, and
//! the server asks here before it does anything, for a person and for an agent alike.
//!
//! A refusal names its field by where it stands in what was checked, such as `body`,
//! `buttons.0.text` or `kind.cards.1.file`.

pub mod address;
pub mod emoji;
pub mod files;
pub mod flow;
pub mod groups;
pub mod message;
pub mod place;
pub mod template;
pub mod text;
