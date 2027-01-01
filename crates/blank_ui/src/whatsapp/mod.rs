//! A customer's phone with a WhatsApp chat in it, as every preview in Blank shows it.
//!
//! What the phone shows is WhatsApp's and not Blank's: its colors are the same in Blank's
//! light and dark look.

mod brush;
mod bubble;
mod cards;
mod colors;
mod flow;
mod formatted;
mod group;
mod lines;
mod list;
mod offer;
mod order;
mod page;
mod permission;
mod phone;
mod place;
mod said;
mod samples;
mod sheet;
mod shop;
mod template;
mod touched;
mod writing;
mod zoom;

pub use brush::Words;
pub use formatted::{Formatted, Look};
pub use group::join_group;
pub use lines::{VoiceLine, contact_line, file_line};
pub use offer::{ChangedOffer, SignUp};
pub use page::{Details, Page, Profile, Reached, blue_tick};
pub use phone::Phone;
pub use place::{first_letters, small_map};
pub use said::Said;
pub use samples::with_samples;
pub use zoom::Zoom;
