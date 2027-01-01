//! One link beside the list: its code and its address.

use blank_protocol::whatsapp::{LinkLine, Opens, Part, WhatsAppNews};
use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use blank_whatsapp::QrCode;
use gpui::{
    App, Context, Div, Entity, IntoElement, Render, SharedString, Subscription, Task, Window, div,
    prelude::*, px,
};

use super::{
    address::Address,
    code::code_box,
    one::read_one,
    question::{Confirmed, Question},
    rows::Links,
};
use crate::whatsapp::{
    Frame, Place, PlaceView,
    parts::{Menu, Notice, SidePanel},
};

/// The side panel of one link.
pub struct LinkPanel {
    pub(super) name: String,
    pub(super) frame: Frame,
    /// The link, and the code of its address.
    pub(super) link: Option<(LinkLine, Option<QrCode>)>,
    reading: Option<Task<()>>,
    /// What is under way: deleting it, or saving its code.
    pub(super) doing: Option<Task<()>>,
    /// Why the last of these wasn't done.
    pub(super) refused: Option<SharedString>,
    address: Entity<Address>,
    pub(super) question: Entity<Question>,
    /// Made when it is drawn first, because it belongs to a window.
    pub(super) menu: Option<(Entity<Menu>, Subscription)>,
    _confirmed: Subscription,
}

impl LinkPanel {
    pub fn new(name: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let question = cx.new(Question::new);
        let delete = |this: &mut Self, _, _: &Confirmed, cx: &mut Context<Self>| this.delete(cx);
        let mut this = Self {
            name,
            frame,
            link: None,
            reading: None,
            doing: None,
            refused: None,
            address: cx.new(|_| Address::default()),
            _confirmed: cx.subscribe(&question, delete),
            question,
            menu: None,
        };
        this.read(cx);
        this
    }

    /// Reads the link. One that is gone closes the panel.
    fn read(&mut self, cx: &mut Context<Self>) {
        let (frame, name) = (self.frame.clone(), self.name.clone());
        self.reading = read_one::<Links, _>(&frame, &name, cx, |this, link, cx| {
            let Some(link) = link else {
                return this.frame.close_side(cx);
            };
            let address = &this.address;
            address.update(cx, |address, cx| address.set(&link.address, cx));
            let code = QrCode::of(&link.address);
            this.link = Some((link, code));
            cx.notify();
        });
    }
}

impl PlaceView for LinkPanel {
    fn turn(&mut self, place: &Place, cx: &mut Context<Self>) -> bool {
        let Place::Link { name } = place else {
            return false;
        };
        if self.name != *name {
            self.name = name.clone();
            self.refused = None;
            self.question.update(cx, |question, cx| question.close(cx));
            self.read(cx);
        }
        true
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Links) && self.doing.is_none() {
            self.read(cx);
        }
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        if let Some((menu, _)) = &self.menu
            && menu.read(cx).is_open()
        {
            menu.update(cx, |menu, cx| menu.close(cx));
            return true;
        }
        self.question.update(cx, |question, cx| question.close(cx))
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        self.doing.as_ref().map(|_| &self.frame)
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        self.refused.clone()
    }
}

impl Render for LinkPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        let close = move |_: &mut Window, cx: &mut App| frame.close_side(cx);
        let Some((link, code)) = self.link.clone() else {
            return SidePanel::new(self.name.clone(), close);
        };
        let opens = match link.opens {
            Opens::Chat => format!("Opens a chat with {}", link.number),
            Opens::Call => format!("Calls {}", link.number),
        };
        let mut panel = SidePanel::new(link.name, close).more(opens);
        if let Some(why) = &self.refused {
            panel = panel.notice(Notice::new(why.clone()));
        }
        let code = code.map(|code| code_box(&code, cx));
        let code = code.map(|code| div().flex().justify_center().mb(px(14.0)).child(code));
        let body = div()
            .id("link-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(20.0))
            .py(px(16.0))
            .children(code)
            .child(self.address.clone())
            .children((!link.text.is_empty()).then(|| first_message(link.text, cx)));
        self.actions(panel, window, cx).child(body)
    }
}

/// What is filled in for a person who opens the link.
fn first_message(words: String, cx: &App) -> Div {
    let title = div().text_meta().text_color(cx.theme().colors.soft);
    div()
        .mt(px(14.0))
        .text_body()
        .line_height(px(19.0))
        .child(title.line_height(px(19.0)).child("First message"))
        .child(words)
}
