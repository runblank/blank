//! The chats: the list at the left, the open chat at the right and everything in it.

mod ad;
mod all_chats;
mod beside;
mod bubble;
mod call;
mod chat_view;
pub mod files;
mod filled;
mod floats;
mod head;
mod in_group;
mod in_short;
mod item;
mod kept;
mod lines;
mod list_view;
mod lock;
pub mod long_list;
mod map;
mod message;
pub mod missed;
pub mod new_chat;
mod news;
mod open_chat;
mod page_card;
mod people;
mod permission;
mod pieces;
mod pins;
mod row;
mod row_of_answers;
mod said;
mod shop;
mod shown;
mod small_picture;
mod sold;
mod voice;

use blank_ui::icons;
use gpui::{AnyElement, prelude::*};

use crate::whatsapp::{Frame, Place};

pub use all_chats::ChatsView;
pub use bubble::{Bubble, Tick};
pub use call::call_bubble;
pub use chat_view::{Bottom, ChatEvent, ChatView};
pub use files::Files;
pub use head::{ChatHead, GroupHead, Head, HeadEvent};
pub use item::ChatItem;
pub use kept::PART;
pub use lines::{DayLine, NewsLine};
pub use list_view::{ChatLine, ChatList, LIST_WIDTH, ListEvent, Missed, NARROW_WIDTH, Wanted};
pub use lock::Lock;
pub use map::map;
pub use message::{ChatMessage, Reached, Way, Wrong};
pub use news::{group_line, news_line};
pub(crate) use open_chat::chats_with;
pub use open_chat::{OpenChat, OpenChatEvent, Who};
pub use people::{People, PeopleEvent, Person};
pub use pieces::room;
pub use pins::Pin;
pub use row::{ChatRow, LastLine, ROW_HEIGHT};
pub use said::{Around, OnPressed, Pressed, Quoted, said};
pub use small_picture::small_picture;
pub use sold::{Shop, box_with, products};

/// The button in the title row that starts a chat with somebody.
fn new_chat_button(frame: &Frame) -> AnyElement {
    frame
        .opens("new-chat", "New chat", Place::NewChat)
        .plain()
        .icon(icons::PLUS)
        .into_any_element()
}
