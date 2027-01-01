//! A customer's phone with a WhatsApp chat in it, as every preview in Blank shows it.
//!
//! What the phone shows is WhatsApp's and not Blank's: its colors are the same in Blank's
//! light and dark look.

mod colors;
mod formatted;
mod phone;
mod zoom;

pub use formatted::{Formatted, Look};
pub use phone::Phone;
pub use zoom::Zoom;
