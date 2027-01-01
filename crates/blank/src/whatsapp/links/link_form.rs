//! Making and changing a link.

use blank_protocol::whatsapp::{LinkLine, Number};
use blank_ui::{PickListEvent, SegmentedEvent};
use blank_whatsapp::{Refusal, SaveLink, rules::links::check_link};
use gpui::{
    AnyElement, App, Context, FocusHandle, IntoElement, Render, SharedString, Subscription, Task,
    Window, div, prelude::*,
};

use super::{
    form::{Form, Progress},
    link_fields::{FIRST_MESSAGE, LinkFields, NAME, NUMBER},
    one::{read_one, read_shown_name},
    rows::Links,
};
use crate::whatsapp::{
    Frame, Place, PlaceView,
    parts::{form_page, phone_side},
};

/// The form of a link.
pub struct LinkForm {
    frame: Frame,
    /// The name of the link that is changed. Missing for a new one.
    was: Option<String>,
    /// That link, once it is read.
    link: Option<LinkLine>,
    progress: Progress,
    /// Made when the window first draws what the link holds.
    fields: Option<(LinkFields, [Subscription; 4])>,
    /// The name customers see above the chat.
    business: String,
    _reading: Option<Task<()>>,
    reading_name: Option<Task<()>>,
}

impl LinkForm {
    pub fn new(link: Option<String>, frame: Frame, cx: &mut Context<Self>) -> Self {
        let came = |this: &mut Self, link: Option<LinkLine>, cx: &mut Context<Self>| {
            if link.is_none() {
                this.frame.back(cx);
            }
            this.link = link;
            cx.notify();
        };
        let was = link.as_ref();
        let reading = was.and_then(|name| read_one::<Links, _>(&frame, name, cx, came));
        Self {
            frame,
            was: link,
            link: None,
            progress: Progress::default(),
            fields: None,
            business: String::new(),
            _reading: reading,
            reading_name: None,
        }
    }

    /// The numbers a link can lead to.
    fn numbers<'a>(&self, cx: &'a App) -> &'a [Number] {
        let store = self.frame.store().map(|store| store.read(cx));
        let standing = store.and_then(|store| store.whatsapp());
        standing.map_or(&[], |standing| &standing.numbers)
    }

    fn make(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let numbers = self.numbers(cx).to_vec();
        if numbers.is_empty() || self.was.is_some() != self.link.is_some() {
            return;
        }
        let fields = LinkFields::new(self.link.as_ref(), &numbers, window, cx);
        let heard = [
            cx.subscribe(&fields.name, |this, field, event, cx| {
                let filled = !field.read(cx).text(cx).is_empty();
                this.touched(NAME, filled, *event, cx);
            }),
            cx.subscribe(&fields.message, |this, field, event, cx| {
                let filled = !field.read(cx).text(cx).is_empty();
                this.touched(FIRST_MESSAGE, filled, *event, cx);
            }),
            cx.subscribe(&fields.number, |this, _, event: &PickListEvent, cx| {
                if matches!(event, PickListEvent::Picked(_)) {
                    this.turn_to_number(cx);
                }
            }),
            cx.subscribe(&fields.opens, |_, _, _: &SegmentedEvent, cx| cx.notify()),
        ];
        self.fields = Some((fields, heard));
        self.turn_to_number(cx);
    }

    /// Another number is chosen: not every one takes calls or has room for a link, and its
    /// customers see another name.
    fn turn_to_number(&mut self, cx: &mut Context<Self>) {
        let Some((fields, _)) = &self.fields else {
            return;
        };
        let name = fields.number.read(cx).chosen().map(str::to_string);
        if self.was.is_none() {
            let mut numbers = self.numbers(cx).iter();
            let number = numbers.find(|number| Some(&number.name) == name.as_ref());
            let takes_calls = number.is_some_and(|number| !number.on_phone);
            fields.let_call(takes_calls, cx);
        }
        self.reading_name = read_shown_name(&self.frame, name, cx, |this, name, cx| {
            this.business = name;
            cx.notify();
        });
        self.progress.known.clear();
        self.check(cx);
        self.ask_workspace(cx);
    }

    /// Why no link can lead to the chosen number.
    fn no_number(&self) -> Option<&Refusal> {
        let mut known = self.progress.known.iter();
        known.find(|one| one.at.as_deref() == Some(NUMBER))
    }
}

impl Form for LinkForm {
    type Saves = SaveLink;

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
        check_link(&self.filled(cx), false)
    }

    fn field(&self, name: &str, cx: &App) -> Option<FocusHandle> {
        self.fields.as_ref()?.0.focus(name, cx)
    }

    fn mark(&self, cx: &mut Context<Self>) {
        if let Some((fields, _)) = &self.fields {
            fields.mark(&self.progress.mistakes, cx);
        }
    }

    fn filled(&self, cx: &App) -> SaveLink {
        let fields = self.fields.as_ref();
        fields.map_or_else(SaveLink::default, |(fields, _)| {
            fields.filled(self.was.as_ref(), cx)
        })
    }

    fn saved(&mut self, cx: &mut Context<Self>) {
        let name = self.filled(cx).name;
        self.frame.open(Place::Link { name }, cx);
    }
}

impl PlaceView for LinkForm {
    fn buttons(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let words = match self.was {
            Some(_) => "Save",
            None => "Create link",
        };
        let off = self.no_number().is_some();
        self.save_button(words, off, cx)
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

impl Render for LinkForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.fields.is_none() {
            self.make(window, cx);
        }
        let row = div().flex().flex_1().min_w_0().min_h_0();
        let Some((fields, _)) = &self.fields else {
            return row;
        };
        let full = self.no_number().map(|refused| refused.why.clone());
        let section = fields.section(&self.progress.mistakes, full, cx);
        row.child(form_page().child(section))
            .child(phone_side(fields.phone(&self.business, cx), cx))
    }
}
