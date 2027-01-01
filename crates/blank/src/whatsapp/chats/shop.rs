//! Reads what the messages of a chat need of the catalog to be shown.

use blank_whatsapp::Content;
use gpui::{Context, Task};

use super::{ChatMessage, sold::Shop};
use crate::whatsapp::{Frame, links::one::read_shown_name};

/// What the messages of the open chat need, read once for each of it.
pub struct ShopHere {
    frame: Frame,
    shop: Shop,
    /// The number of the business the chat is on.
    number: String,
    shows_catalog: bool,
    reading_name: Option<Task<()>>,
}

impl ShopHere {
    pub fn new(frame: Frame) -> Self {
        Self {
            frame,
            shop: Shop::default(),
            number: String::new(),
            shows_catalog: false,
            reading_name: None,
        }
    }

    pub fn shop(&self) -> &Shop {
        &self.shop
    }

    /// Takes the messages that are here now, in a chat on `number`.
    pub fn look_at(&mut self, number: &str, messages: &[ChatMessage], cx: &mut Context<Self>) {
        if self.number != number {
            self.number = number.to_string();
            self.shows_catalog = false;
        }
        let mut contents = messages.iter().map(|message| &message.content);
        let shows_catalog = contents.any(|content| matches!(content, Content::Catalog { .. }));
        if shows_catalog && !self.shows_catalog {
            self.shows_catalog = true;
            self.read_name(cx);
        }
    }

    fn read_name(&mut self, cx: &mut Context<Self>) {
        let (frame, number) = (self.frame.clone(), Some(self.number.clone()));
        self.reading_name = read_shown_name(&frame, number, cx, |this, name, cx| {
            this.shop.business = name.into();
            cx.notify();
        });
    }
}
