//! The parts that many WhatsApp screens share. Each is made once, here.

pub mod notice;
pub mod state_mark;

pub use notice::{Notice, NoticeSign};
pub use state_mark::{StateMark, StateTone};
