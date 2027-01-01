//! The view of each place.

use std::rc::Rc;

use gpui::{App, prelude::*};

use super::frame::AnyPlace;
use super::{Frame, Place, chats, empty::NoPlace, write};

/// Makes the view of a place.
pub(super) fn view_of(place: &Place, frame: Frame, cx: &mut App) -> Rc<dyn AnyPlace> {
    match place {
        Place::Chats { chat } => {
            Rc::new(cx.new(|cx| chats::ChatsView::new(chat.clone(), frame, cx)))
        }
        Place::Missed { campaign, why } => Rc::new(
            cx.new(|cx| chats::missed::MissedView::new(campaign.clone(), why.clone(), frame, cx)),
        ),
        Place::NewChat => Rc::new(cx.new(|cx| chats::new_chat::NewChat::new(frame, cx))),
        Place::ChooseTemplate { chat } => Rc::new(
            cx.new(|cx| write::choose_template::ChooseTemplate::new(chat.clone(), frame, cx)),
        ),
        Place::Say { chat, what } => {
            Rc::new(cx.new(|cx| write::say::SayDialog::new(chat.clone(), *what, frame, cx)))
        }
        _ => Rc::new(cx.new(|_| NoPlace)),
    }
}
