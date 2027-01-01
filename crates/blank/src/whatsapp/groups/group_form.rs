//! Making a group.

use blank_protocol::whatsapp::Number;
use blank_ui::PickListEvent;
use blank_whatsapp::{Refusal, SaveGroup, rules::groups::check_group, stops};
use gpui::{
    AnyElement, App, Context, FocusHandle, IntoElement, Render, Subscription, Task, Window, div,
    prelude::*,
};

use super::group_fields::{GroupFields, NAME};
use crate::whatsapp::{
    Frame, Place, PlaceView,
    links::{
        form::{Form, Progress},
        one::read_shown_name,
    },
    parts::{form_page, phone_side},
    write::send::did_not_work,
};

/// The form of a group.
pub struct GroupForm {
    frame: Frame,
    progress: Progress,
    /// Made when the window first draws what the group holds.
    pub(super) fields: Option<(GroupFields, [Subscription; 3])>,
    /// The name customers see above the chat.
    business: String,
    reading_name: Option<Task<()>>,
}

impl GroupForm {
    pub fn new(_group: Option<String>, frame: Frame, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            frame,
            progress: Progress::default(),
            fields: None,
            business: String::new(),
            reading_name: None,
        };
        this.read_name(None, cx);
        this
    }

    fn read_name(&mut self, number: Option<String>, cx: &mut Context<Self>) {
        self.reading_name =
            read_shown_name(&self.frame, number, cx, |this: &mut Self, name, cx| {
                this.business = name;
                cx.notify();
            });
    }

    /// The numbers of the business. Empty until they are known.
    fn numbers<'a>(&self, cx: &'a App) -> &'a [Number] {
        let store = self.frame.store().map(|store| store.read(cx));
        let standing = store.and_then(|store| store.whatsapp());
        standing.map_or(&[], |standing| &standing.numbers)
    }

    fn make(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let numbers = self.numbers(cx).iter().filter(|number| can_have(number));
        let numbers: Vec<String> = numbers.map(|number| number.name.clone()).collect();
        if numbers.is_empty() {
            return;
        }
        let fields = GroupFields::new(numbers, window, cx);
        let heard = [
            cx.subscribe(&fields.name, |this, field, event, cx| {
                let filled = !field.read(cx).text(cx).is_empty();
                this.touched(NAME, filled, *event, cx);
            }),
            cx.observe(&fields.about, |_, _, cx| cx.notify()),
            cx.subscribe(&fields.number, |this, list, _: &PickListEvent, cx| {
                let number = list.read(cx).chosen().map(str::to_string);
                this.read_name(number, cx);
            }),
        ];
        let number = fields.number.read(cx).chosen().map(str::to_string);
        self.fields = Some((fields, heard));
        self.read_name(number, cx);
    }

    /// Lets in only the people somebody approves, or everybody with the link.
    pub(super) fn set_joining(&mut self, approved: bool, cx: &mut Context<Self>) {
        if let Some((fields, _)) = &mut self.fields {
            fields.approved = approved;
            cx.notify();
        }
    }
}

/// Meta allows groups only for a number with the blue tick that is not on a phone.
fn can_have(number: &Number) -> bool {
    number.blue_tick && !number.on_phone
}

impl GroupForm {
    /// Saves the group.
    fn send(&mut self, cx: &mut Context<Self>) {
        let with = self.filled(cx);
        let store = self.frame.store().map(|store| store.read(cx));
        let asked = store.and_then(|store| store.whatsapp_do::<SaveGroup>(&with, cx));
        self.progress.saving = Some(cx.spawn(async move |this, cx| {
            let done = match asked {
                Some(asked) => asked.await.ok(),
                None => None,
            };
            this.update(cx, |this, cx| {
                this.progress.saving = None;
                this.progress.refused = match done {
                    Some(done) => match done.gave {
                        Some(saved) => {
                            // Its chat opens, with who is in it beside it.
                            let group = saved.group;
                            return this.frame.open(Place::GroupInfo { group }, cx);
                        }
                        None if stops(&done.refused) => {
                            let refused = done.refused.into_iter();
                            refused.filter(|refused| !refused.warns).collect()
                        }
                        None => vec![did_not_work()],
                    },
                    None => vec![did_not_work()],
                };
                this.check(cx);
            })
            .ok();
        }));
    }
}

impl Form for GroupForm {
    type Saves = SaveGroup;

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
        check_group(&self.filled(cx))
    }

    fn field(&self, name: &str, cx: &App) -> Option<FocusHandle> {
        self.fields.as_ref()?.0.focus(name, cx)
    }

    fn mark(&self, cx: &mut Context<Self>) {
        if let Some((fields, _)) = &self.fields {
            fields.mark(&self.progress.mistakes, cx);
        }
    }

    fn filled(&self, cx: &App) -> SaveGroup {
        let fields = self.fields.as_ref();
        fields.map_or_else(SaveGroup::default, |(fields, _)| fields.filled(cx))
    }

    fn saved(&mut self, cx: &mut Context<Self>) {
        self.frame.back(cx);
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.progress.refused.clear();
        self.check(cx);
        let busy = self.fields.is_none() || self.progress.is_saving();
        if !busy && !self.go_to_mistake(window, cx) {
            self.send(cx);
        }
    }
}

impl PlaceView for GroupForm {
    fn buttons(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.save_button("Make group", false, cx)
    }
}

impl Render for GroupForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let row = div().flex().flex_1().min_w_0().min_h_0();
        if self.fields.is_none() {
            self.make(window, cx);
        }
        let Some((fields, _)) = &self.fields else {
            return row;
        };
        let phone = fields.phone(&self.business, cx);
        let mistakes = &self.progress.mistakes;
        let sections = fields.sections(mistakes, cx);
        row.child(form_page().children(sections))
            .child(phone_side(phone, cx))
    }
}
