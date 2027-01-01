//! What a group's chat has and does that no other chat does.

use blank_protocol::whatsapp::Group;
use gpui::{Context, SharedString};

use super::{GroupHead, Head, OpenChat};
use crate::whatsapp::{Place, groups::over_since};

/// Adds to the top of a chat what belongs to its group.
pub fn group_head(head: Head, group: &Group) -> Head {
    let over = over_since(group).is_some();
    Head {
        phone: first_names(group),
        group: Some(GroupHead {
            photo: group.photo.clone(),
            asked: if over { 0 } else { group.line.asked },
        }),
        ..head
    }
}

/// The people of a group by their first names.
fn first_names(group: &Group) -> SharedString {
    let people = group.members.iter();
    let names = people.filter_map(|member| member.person.split_whitespace().next());
    let names: Vec<&str> = names.collect();
    match names.is_empty() {
        true => "Nobody has joined yet".into(),
        false => names.join(", ").into(),
    }
}

impl OpenChat {
    /// Shows the group's people beside the chat.
    pub(super) fn show_info(&self, cx: &mut Context<Self>) {
        if let Some(group) = &self.group {
            let group = group.line.id.clone();
            self.frame.open(Place::GroupInfo { group }, cx);
        }
    }

    /// Shows the group's people beside the chat, or hides them again.
    pub(super) fn press_info(&self, cx: &mut Context<Self>) {
        match self.has_side {
            true => self.frame.close_side(cx),
            false => self.show_info(cx),
        }
    }
}
