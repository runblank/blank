//! The flow that the button of a template opens, for the phone that shows the template.

use std::rc::Rc;

use blank_protocol::{
    call,
    whatsapp::{ByName, Part},
};
use blank_ui::whatsapp::Phone;
use blank_whatsapp::{ButtonKind, Flow, Template};
use gpui::{App, Context, Subscription, Task, prelude::*};

use crate::{
    store::StoreEvent,
    whatsapp::{
        Frame,
        chats::Files,
        parts::{Pictures, ask, pictures_of},
    },
};

/// Reads the flow of a template, with the pictures on its screens.
pub struct FlowBehindButton {
    frame: Frame,
    /// The name of the flow that is wanted. Empty when the template opens none.
    name: String,
    flow: Option<Rc<Flow>>,
    pictures: Pictures,
    reading: Option<Task<()>>,
    _heard: Option<Subscription>,
    _pictured: Subscription,
}

impl FlowBehindButton {
    pub fn new(frame: Frame, cx: &mut Context<Self>) -> Self {
        let store = frame.store().cloned();
        let heard = store.as_ref().map(|store| {
            cx.subscribe(store, |this, _, event, cx| {
                if let StoreEvent::WhatsApp(news) = event
                    && news.parts.contains(&Part::Flows)
                {
                    this.read(cx);
                }
            })
        });
        let files = cx.new(|_| Files::new(store));
        let pictured = cx.observe(&files, |_, _, cx| cx.notify());
        Self {
            frame,
            name: String::new(),
            flow: None,
            pictures: Rc::new(move |file, cx| Files::picture(&files, file, cx)),
            reading: None,
            _heard: heard,
            _pictured: pictured,
        }
    }

    /// Reads the flow that this template opens, when it is another one than before. It tells
    /// whoever observes it when the flow is there.
    pub fn follow(&mut self, template: &Template, cx: &mut Context<Self>) {
        let mut buttons = template.buttons.iter();
        let button = buttons.find(|button| button.kind == ButtonKind::Flow);
        let name = button.map_or("", |button| button.value.as_str());
        if self.name != name {
            self.name = name.to_string();
            self.flow = None;
            self.read(cx);
        }
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        self.reading = None;
        if self.name.is_empty() {
            return;
        }
        let asked = ByName {
            name: self.name.clone(),
        };
        let frame = self.frame.clone();
        self.reading = ask::<call::WhatsAppFlow, _>(&frame, asked, cx, |this, found, cx| {
            this.flow = found.map(|found| Rc::new(found.flow));
            cx.notify();
        });
    }

    /// Lets the button on `phone` play the flow.
    pub fn play_on(&self, phone: Phone, cx: &App) -> Phone {
        match &self.flow {
            Some(flow) => phone
                .pictures(pictures_of(flow, &self.pictures, cx))
                .flow(flow.clone()),
            None => phone,
        }
    }
}
