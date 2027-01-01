//! Groups: who is in them, who wants to join, and their links.

mod group_fields;
pub mod group_form;
pub mod info;
mod info_top;
mod link_people;
mod people;
mod picture;
pub mod send_link;

use blank_protocol::whatsapp::{Group, GroupState};

pub use picture::group_picture;

/// When nobody could write in the group any more: it was deleted, or WhatsApp closed it.
pub fn over_since(group: &Group) -> Option<i64> {
    match group.line.state {
        GroupState::Deleted { at } | GroupState::Closed { at } => Some(at),
        GroupState::Making | GroupState::Failed { .. } | GroupState::Open => None,
    }
}
