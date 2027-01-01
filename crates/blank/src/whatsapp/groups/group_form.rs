//! Making a group.

use blank_protocol::whatsapp::Number;
use blank_whatsapp::{Refusal, SaveGroup, rules::groups::check_group};
use gpui::{
    AnyElement, App, Context, FocusHandle, IntoElement, Render, Subscription, Window, div,
    prelude::*,
};

use super::group_fields::{GroupFields, NAME};
use crate::whatsapp::{
    Frame, PlaceView,
    links::form::{Form, Progress},
    parts::form_page,
};

/// The form of a group.
pub struct GroupForm {
    frame: Frame,
    progress: Progress,
    /// Made when the window first draws what the group holds.
    pub(super) fields: Option<(GroupFields, [Subscription; 2])>,
}

impl GroupForm {
    pub fn new(_group: Option<String>, frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self {
            frame,
            progress: Progress::default(),
            fields: None,
        }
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
        ];
        self.fields = Some((fields, heard));
    }
}

/// Meta allows groups only for a number with the blue tick that is not on a phone.
fn can_have(number: &Number) -> bool {
    number.blue_tick && !number.on_phone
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
        let mistakes = &self.progress.mistakes;
        let section = fields.section(mistakes, cx);
        row.child(form_page().child(section))
    }
}
