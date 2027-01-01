//! The parts that many WhatsApp screens share. Each is made once, here.

pub mod amount;
pub mod notice;
pub mod popup;
pub mod state_mark;
pub mod when;

pub use notice::{Notice, NoticeSign};
pub use popup::{popup_frame, popup_under, pressed_at};
pub use state_mark::{StateMark, StateTone};
pub use when::When;
