//! Turning speech into words on this computer, and keeping the language packs it needs.

mod events;
mod listen;
pub mod packs;

pub use events::{Event, Events, Recv};
pub use listen::{Listener, SAMPLE_RATE};
pub use packs::{Language, Pack, all_codes, language_name, pack_for, packs};
