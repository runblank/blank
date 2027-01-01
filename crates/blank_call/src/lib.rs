//! The sound of a call: the voices between this computer's microphone and loudspeaker and
//! Meta. They never go through the workspace's server, which only passes on how each side can
//! be reached.

mod call;
mod clean;
pub mod connection;
pub mod incoming;
mod line;
mod link;
mod outgoing;
mod player;
mod speaker;
mod stretch;
mod tone;

use std::sync::{Mutex, MutexGuard};

pub use call::{Call, Event, Problem};
pub use player::Player;
pub use tone::Ringing;

/// How many samples a second everything in here has.
const RATE: u32 = 48_000;

/// How much sound is worked on at once: 10 ms.
const BLOCK: usize = RATE as usize / 100;

/// One channel of sound, 10 ms long.
type Block = [f32; BLOCK];

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
