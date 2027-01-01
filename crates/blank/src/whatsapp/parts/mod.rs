//! The parts that many WhatsApp screens share. Each is made once, here.

pub mod amount;
pub mod notice;
pub mod state_mark;
pub mod when;

pub use notice::{Notice, NoticeSign};
pub use state_mark::{StateMark, StateTone};
pub use when::When;
