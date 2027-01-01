//! Making and changing a flow: its screens, what stands on each of them, and where the
//! answers go. A phone beside it plays the whole flow.

mod draft;

use blank_protocol::{
    Nothing, call,
    whatsapp::{Part, WhatsAppNews},
};
use blank_whatsapp::{Content, Flow, FlowScreen};
use gpui::{App, Context, Div, IntoElement, Render, Window, div, prelude::*};

use crate::whatsapp::{
    Frame, PlaceView,
    parts::{form_page, phone, phone_side},
    template_form::{asking::ask, beside::business_name},
};

/// What the button of the first screen says until somebody writes something else.
const GOES_ON: &str = "Continue";

/// What a form begins with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FlowStart {
    New,
    /// The flow of this name, to change it.
    Edit(String),
    /// A copy of the flow of this name.
    Copy(String),
}

/// The form of a flow.
///
/// The phone shows what `flow` says.
pub struct FlowForm {
    frame: Frame,
    start: FlowStart,
    flow: Flow,
    /// The name customers see above a chat.
    business: String,
    /// The screen that is shown.
    screen: usize,
    /// The phone shows the screen, and not the chat.
    playing: bool,
}

fn new_screen(button: &str) -> FlowScreen {
    FlowScreen {
        button: button.to_string(),
        ..FlowScreen::default()
    }
}

impl FlowForm {
    pub fn new(start: FlowStart, frame: Frame, cx: &mut Context<Self>) -> Self {
        let store = frame.store().cloned();
        let lists = store.as_ref().map(|store| store.read(cx).lists());
        let first = lists.and_then(|lists| Some(lists.first()?.name.clone()));
        let flow = Flow {
            answers_go_to: first,
            screens: vec![new_screen(GOES_ON)],
            ..Flow::default()
        };
        let mut this = Self {
            flow,
            business: String::new(),
            screen: 0,
            playing: true,
            start,
            frame,
        };
        this.read_business(cx);
        this.begin(cx);
        this
    }

    fn read_business(&mut self, cx: &mut Context<Self>) {
        ask::<call::WhatsAppAccount, _>(&self.frame, Nothing {}, cx, |this, found, cx| {
            this.business = found.as_ref().map(business_name).unwrap_or_default();
            cx.notify();
        });
    }

    /// Shows a screen of the flow in the form and on the phone.
    fn show_screen(&mut self, screen: usize, cx: &mut Context<Self>) {
        self.screen = screen;
        self.playing = true;
        cx.notify();
    }

    /// The flow on a phone. A tap there goes to the same screen in the form.
    fn phone(&self, cx: &mut Context<Self>) -> Div {
        let or = |words: &String, other: &str| match words.is_empty() {
            true => other.to_string(),
            false => words.clone(),
        };
        let flow = &self.flow;
        let message = Content::Flow {
            text: or(&flow.text, "Fill in this form"),
            label: or(&flow.label, &or(&flow.name, "Open")),
            flow: flow.name.clone(),
        };
        let this = cx.weak_entity();
        let go = move |screen: Option<usize>, _: &mut Window, cx: &mut App| {
            let went = this.update(cx, |this, cx| match screen {
                Some(screen) => this.show_screen(screen, cx),
                None => {
                    this.playing = false;
                    cx.notify();
                }
            });
            went.ok();
        };
        let phone = phone("flow-phone", self.business.clone())
            .flow(flow.clone())
            .screen(self.playing.then_some(self.screen), go)
            .says([message]);
        phone_side(phone, cx)
    }
}

impl PlaceView for FlowForm {
    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Number) {
            self.read_business(cx);
        }
    }
}

impl Render for FlowForm {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(form_page())
            .child(self.phone(cx))
    }
}
