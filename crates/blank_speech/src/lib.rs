//! Turning speech into words on this computer, and keeping the language packs it needs.
//!
//! A [`Listener`] takes mono 16 kHz sound in small chunks, downloads the language pack
//! for the language it is given, and reports words and language events on an awaitable
//! queue. No sound is written to disk or sent anywhere.

mod events;
mod listen;
pub mod packs;

pub use events::{Event, Events, Recv};
pub use listen::{Listener, SAMPLE_RATE};
pub use packs::{
    LANGUAGE_FILE, Language, Pack, all_codes, language_name, pack_for, packs, read_language,
    write_language,
};
