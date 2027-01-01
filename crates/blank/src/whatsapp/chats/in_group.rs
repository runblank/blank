//! What a group's chat has and does that no other chat does.

use blank_protocol::whatsapp::{Chat, Group, GroupState};
use blank_whatsapp::{Clock, MarkAction, MarkMessage, refusals::groups};
use gpui::{Context, SharedString};

use super::{GroupHead, Head, Lock, OpenChat, Pin, in_short::in_short};
use crate::whatsapp::{Place, groups::over_since, parts::NoticeSign};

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

/// Why nobody can write in a group any more.
pub fn group_lock(group: &Group) -> Option<Lock> {
    let clock = Clock::of(None);
    let why = match group.line.state {
        GroupState::Deleted { at } => groups::deleted(at, &clock),
        GroupState::Closed { at } => groups::closed(at, &clock),
        GroupState::Making | GroupState::Failed { .. } | GroupState::Open => return None,
    };
    Some(Lock {
        words: why.why.into(),
        sign: NoticeSign::Clock,
        button: None,
    })
}

/// The pinned messages of a group's chat, while messages can still be pinned in it.
pub fn group_pins(group: &Group, chat: &Chat) -> Option<Vec<Pin>> {
    if group_lock(group).is_some() {
        return None;
    }
    let pins = chat.pinned.iter().map(|pinned| Pin {
        message: pinned.message.clone().into(),
        words: in_short(&pinned.content),
        until: pinned.until,
    });
    Some(pins.collect())
}

impl OpenChat {
    /// Pins a message over the chat for so many days, or takes it off without any.
    pub(super) fn pin(
        &mut self,
        message: &SharedString,
        days: Option<u32>,
        cx: &mut Context<Self>,
    ) {
        let action = match days {
            Some(_) => MarkAction::Pin,
            None => MarkAction::Unpin,
        };
        let mark = MarkMessage {
            message: message.to_string(),
            action,
            emoji: None,
            days,
        };
        self.run::<MarkMessage>(&mark, cx);
    }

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
