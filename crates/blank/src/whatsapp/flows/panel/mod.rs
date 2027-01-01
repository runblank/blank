//! One flow beside the list: how it stands, what can be done, and the flow itself on a phone.

mod actions;

use std::rc::Rc;

use blank_protocol::{
    Nothing, call,
    whatsapp::{ByName, FlowFound, Part, WhatsAppNews},
};
use blank_theme::ActiveTheme;
use blank_whatsapp::{Content, Flow};
use gpui::{
    App, Context, Div, Entity, FontWeight, IntoElement, Render, SharedString, Subscription, Task,
    Window, div, prelude::*, px,
};

use super::rows::state_mark;
use crate::whatsapp::{
    Frame, Place, PlaceView,
    chats::Files,
    parts::{Menu, Notice, Pictures, SidePanel, ask, phone, pictures_of},
    template_form::beside::business_name,
};

/// The side panel of one flow.
pub struct FlowPanel {
    frame: Frame,
    /// The flow that is wanted. The one before it shows until this one was read.
    flow: String,
    found: Option<FlowFound>,
    /// The name customers see above a chat.
    business: String,
    /// The pictures on its screens.
    pictures: Pictures,
    /// The menu under the dots.
    menu: Option<Entity<Menu>>,
    /// What was asked last was not done, and why.
    refused: Option<SharedString>,
    reading: Option<Task<()>>,
    around: Option<Task<()>>,
    doing: Option<Task<()>>,
    _heard: Option<Subscription>,
    _pictured: Subscription,
}

impl FlowPanel {
    pub fn new(flow: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let files = cx.new(|_| Files::new(frame.store().cloned()));
        let pictured = cx.observe(&files, |_, _, cx| cx.notify());
        let mut this = Self {
            frame,
            flow,
            found: None,
            business: String::new(),
            pictures: Rc::new(move |file, cx| Files::picture(&files, file, cx)),
            menu: None,
            refused: None,
            reading: None,
            around: None,
            doing: None,
            _heard: None,
            _pictured: pictured,
        };
        this.read(cx);
        this.read_business(cx);
        this
    }

    /// Reads the flow. It closes the panel when the flow is gone.
    fn read(&mut self, cx: &mut Context<Self>) {
        let asked = ByName {
            name: self.flow.clone(),
        };
        let frame = self.frame.clone();
        self.reading = ask::<call::WhatsAppFlow, _>(&frame, asked, cx, |this, found, cx| {
            match found {
                Some(found) => this.found = Some(found),
                None => this.frame.close_side(cx),
            }
            cx.notify();
        });
    }

    fn read_business(&mut self, cx: &mut Context<Self>) {
        let frame = self.frame.clone();
        self.around = ask::<call::WhatsAppAccount, _>(&frame, Nothing {}, cx, |this, found, cx| {
            this.business = found.as_ref().map(business_name).unwrap_or_default();
            cx.notify();
        });
    }

    /// Where the answers go, with a way to that list.
    fn goes_to(&self, flow: &Flow, cx: &App) -> Div {
        let colors = cx.theme().colors;
        let line = div()
            .flex()
            .flex_none()
            .gap(px(4.0))
            .pt(px(12.0))
            .px(px(20.0))
            .text_color(colors.soft);
        let Some(name) = &flow.answers_go_to else {
            return line.child("Answers are shown in the chat");
        };
        let store = self.frame.store().map(|store| store.read(cx));
        let mut lists = store.iter().flat_map(|store| store.lists());
        let list = lists.find(|list| list.name == *name);
        let list = list.map(|list| list.id.clone());
        let frame = self.frame.clone();
        let words = div().id("flow-list").min_w_0().truncate();
        let words = words.child(name.clone()).when_some(list, |this, list| {
            this.text_color(colors.wait)
                .font_weight(FontWeight::MEDIUM)
                .hover(|style| style.underline())
                .cursor_pointer()
                .on_click(move |_, _, cx| frame.open_list(list.clone(), None, cx))
        });
        line.child(div().flex_none().child("Answers are saved in"))
            .child(words)
    }

    /// The message with the flow on a phone. Its button plays the flow.
    fn phone(&self, flow: &Flow, cx: &App) -> Div {
        let message = Content::Flow {
            text: flow.text.clone(),
            label: flow.label.clone(),
            flow: flow.name.clone(),
        };
        let phone = phone("flow-phone", self.business.clone())
            .pictures(pictures_of(flow, &self.pictures, cx))
            .flow(flow.clone())
            .says([message]);
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .justify_center()
            .overflow_hidden()
            .py(px(12.0))
            .child(phone)
    }
}

impl PlaceView for FlowPanel {
    fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.menu.as_ref().filter(|menu| menu.read(cx).is_open());
        let Some(menu) = open.cloned() else {
            return false;
        };
        menu.update(cx, |menu, cx| menu.close(cx));
        true
    }

    fn turn(&mut self, place: &Place, cx: &mut Context<Self>) -> bool {
        let Place::Flow { flow } = place else {
            return false;
        };
        if self.flow != *flow {
            self.flow = flow.clone();
            self.refused = None;
            self.read(cx);
        }
        true
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Flows) {
            self.read(cx);
        }
        if news.parts.contains(&Part::Standing) {
            self.read_business(cx);
        }
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        self.doing.as_ref().map(|_| &self.frame)
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        self.refused.clone()
    }
}

impl Render for FlowPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let menu = self.menu(window, cx);
        let frame = self.frame.clone();
        let close = move |_: &mut Window, cx: &mut App| frame.close_side(cx);
        let Some(found) = &self.found else {
            return SidePanel::new(self.flow.clone(), close);
        };
        let flow = &found.flow;
        let mut panel = SidePanel::new(flow.name.clone(), close).mark(state_mark(found.state));
        if let Some(why) = &found.why {
            panel = panel.reason(why.clone(), cx);
        }
        if let Some(why) = &found.not_asked_for {
            panel = panel.notice(Notice::new(why.clone()));
        }
        if let Some(why) = &self.refused {
            panel = panel.notice(Notice::new(why.clone()));
        }
        self.actions(found, panel, menu, cx)
            .children(self.why_not_yet(found, cx))
            .child(self.goes_to(flow, cx))
            .child(self.phone(flow, cx))
    }
}
