//! Making and changing an ad greeting.

use blank_protocol::whatsapp::AdGreeting;
use blank_whatsapp::{Refusal, SaveAdGreeting, rules::links::check_ad_greeting};
use gpui::{
    AnyElement, App, Context, FocusHandle, IntoElement, Render, SharedString, Subscription, Task,
    Window, div, prelude::*,
};

use super::{
    form::{Form, Progress},
    greeting_fields::{FIRST_MESSAGE, GreetingFields, NAME, QUESTIONS, TEXT},
    one::{read_one, read_shown_name},
    rows::Greetings,
};
use crate::whatsapp::{
    Frame, Place, PlaceView,
    parts::{form_page, phone_side},
};

/// What a greeting starts from.
pub enum GreetingStart {
    New,
    /// It changes the one of this name.
    Edit(String),
    /// It is a new one like the one of this name.
    Copy(String),
}

/// The form of an ad greeting.
pub struct GreetingForm {
    frame: Frame,
    start: GreetingStart,
    /// What it starts from, once it is read.
    greeting: Option<AdGreeting>,
    progress: Progress,
    /// Made when the window first draws what the greeting holds.
    fields: Option<(GreetingFields, [Subscription; 4])>,
    /// The name customers see above the chat.
    business: String,
    _reading: [Option<Task<()>>; 2],
}

impl GreetingForm {
    pub fn new(start: GreetingStart, frame: Frame, cx: &mut Context<Self>) -> Self {
        let read = match &start {
            GreetingStart::New => None,
            GreetingStart::Edit(name) | GreetingStart::Copy(name) => Some(name),
        };
        let came = |this: &mut Self, greeting: Option<AdGreeting>, cx: &mut Context<Self>| {
            if greeting.is_none() {
                this.frame.back(cx);
            }
            this.greeting = greeting;
            cx.notify();
        };
        let read = read.and_then(|name| read_one::<Greetings, _>(&frame, name, cx, came));
        let shown = read_shown_name(&frame, None, cx, |this: &mut Self, name, cx| {
            this.business = name;
            cx.notify();
        });
        Self {
            frame,
            start,
            greeting: None,
            progress: Progress::default(),
            fields: None,
            business: String::new(),
            _reading: [read, shown],
        }
    }

    fn make(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let greeting = self.greeting.as_ref();
        let name = match (&self.start, greeting) {
            (GreetingStart::New, _) => String::new(),
            (_, None) => return,
            (GreetingStart::Edit(_), Some(greeting)) => greeting.name.clone(),
            (GreetingStart::Copy(_), Some(greeting)) => format!("{}, copy", greeting.name),
        };
        let fields = GreetingFields::new(&name, greeting, window, cx);
        let heard = [
            cx.subscribe(&fields.name, |this, field, event, cx| {
                let filled = !field.read(cx).text(cx).is_empty();
                this.touched(NAME, filled, *event, cx);
            }),
            cx.subscribe(&fields.text, |this, area, event, cx| {
                let filled = !area.read(cx).text(cx).is_empty();
                this.touched(TEXT, filled, *event, cx);
            }),
            cx.subscribe(&fields.questions, |this, questions, event, cx| {
                let filled = !questions.read(cx).written(cx).is_empty();
                this.touched(QUESTIONS, filled, *event, cx);
            }),
            cx.subscribe(&fields.first_message, |this, field, event, cx| {
                let filled = !field.read(cx).text(cx).is_empty();
                this.touched(FIRST_MESSAGE, filled, *event, cx);
            }),
        ];
        self.fields = Some((fields, heard));
        self.check(cx);
    }
}

impl Form for GreetingForm {
    type Saves = SaveAdGreeting;

    fn frame(&self) -> &Frame {
        &self.frame
    }

    fn progress(&mut self) -> &mut Progress {
        &mut self.progress
    }

    fn made(&self) -> &Progress {
        &self.progress
    }

    fn wrong(&self, cx: &App) -> Vec<Refusal> {
        check_ad_greeting(&self.filled(cx), false)
    }

    fn field(&self, name: &str, cx: &App) -> Option<FocusHandle> {
        self.fields.as_ref()?.0.focus(name, cx)
    }

    fn mark(&self, cx: &mut Context<Self>) {
        if let Some((fields, _)) = &self.fields {
            fields.mark(&self.progress.mistakes, cx);
        }
    }

    fn filled(&self, cx: &App) -> SaveAdGreeting {
        let fields = self.fields.as_ref();
        let now = fields.map_or_else(SaveAdGreeting::default, |(fields, _)| fields.filled(cx));
        let number = self.greeting.as_ref();
        SaveAdGreeting {
            number: number.and_then(|greeting| greeting.number.clone()),
            was: match &self.start {
                GreetingStart::Edit(name) => Some(name.clone()),
                GreetingStart::New | GreetingStart::Copy(_) => None,
            },
            ..now
        }
    }

    fn saved(&mut self, cx: &mut Context<Self>) {
        let name = self.filled(cx).name;
        self.frame.open(Place::Greeting { name }, cx);
    }
}

impl PlaceView for GreetingForm {
    fn buttons(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let words = match self.start {
            GreetingStart::Edit(_) => "Save",
            GreetingStart::New | GreetingStart::Copy(_) => "Create greeting",
        };
        self.save_button(words, false, cx)
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        self.progress.is_saving().then_some(&self.frame)
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        self.progress.why()
    }

    fn has_words(&self) -> bool {
        true
    }
}

impl Render for GreetingForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.fields.is_none() {
            self.make(window, cx);
        }
        let row = div().flex().flex_1().min_w_0().min_h_0();
        let Some((fields, _)) = &self.fields else {
            return row;
        };
        let sections = fields.sections(&self.progress.mistakes, cx);
        row.child(form_page().children(sections))
            .child(phone_side(fields.phone(&self.business, cx), cx))
    }
}
