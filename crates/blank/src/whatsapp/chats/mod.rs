//! The chats: the list at the left, the open chat at the right and everything in it.

mod bubble;
mod lines;
mod row;

pub use bubble::{Bubble, Tick};
pub use lines::{DayLine, NewsLine};
pub use row::{ChatRow, LastLine, ROW_HEIGHT};
