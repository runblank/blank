//! What Meta allows, with the words of each refusal. A form asks here while somebody types, and
//! the server asks here before it does anything, for a person and for an agent alike.
//!
//! A refusal names its field by where it stands in what was checked, such as `body`,
//! `buttons.0.text` or `kind.cards.1.file`.

pub mod accounts;
pub mod address;
pub mod campaigns;
mod deliver;
pub mod emoji;
pub mod files;
pub mod flow;
pub mod groups;
pub mod links;
pub mod message;
pub mod numbers;
pub mod offers;
pub mod place;
pub mod reach;
pub mod selling;
pub mod template;
pub mod text;
pub mod values;

/// What a field says that can't stay empty and has no words of its own.
pub const EMPTY: &str = "This can't be empty.";

#[cfg(test)]
mod tests;
