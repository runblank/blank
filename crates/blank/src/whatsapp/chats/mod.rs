//! The chats: the list at the left, the open chat at the right and everything in it.

mod bubble;
mod chat_view;
mod filled;
mod floats;
mod head;
mod lines;
mod list_view;
mod lock;
pub mod long_list;
mod map;
mod message;
pub mod missed;
pub mod new_chat;
mod news;
mod people;
mod pieces;
mod row;
mod said;
mod voice;

use blank_ui::icons;
use gpui::{AnyElement, Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, Place, PlaceView};

pub use bubble::{Bubble, Tick};
pub use chat_view::{Bottom, ChatEvent, ChatView};
pub use head::{ChatHead, Head, HeadEvent};
pub use lines::{DayLine, NewsLine};
pub use list_view::{ChatLine, ChatList, LIST_WIDTH, ListEvent, Missed, Wanted};
pub use lock::Lock;
pub use map::map;
pub use message::{ChatMessage, Way, Wrong};
pub use news::news_line;
pub use people::{People, PeopleEvent, Person};
pub use row::{ChatRow, LastLine, ROW_HEIGHT};
pub use said::{Around, OnPressed, Pressed, Quoted, said};

/// All chats and the open one.
pub struct ChatsView {
    frame: Frame,
}

impl ChatsView {
    pub fn new(_chat: Option<String>, frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self { frame }
    }
}

impl PlaceView for ChatsView {
    fn buttons(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            self.frame
                .opens("new-chat", "New chat", Place::NewChat)
                .plain()
                .icon(icons::PLUS)
                .into_any_element(),
        ]
    }
}

impl Render for ChatsView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
