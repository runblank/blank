//! Making and changing a sign-up link.

use blank_protocol::whatsapp::SignupLink;
use blank_ui::{PickChoice, PickListEvent, Segmented, SegmentedEvent};
use blank_whatsapp::{Refusal, SaveSignupLink, rules::links::check_signup_link};
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, IntoElement, Render, SharedString, Subscription,
    Task, Window, div, prelude::*,
};

use super::{
    sign_up::{as_saved, sign_up_phone},
    sign_up_fields::{CODE, MESSAGE, NUMBER, SAVE_IN, SignUpFields, first_link},
    sign_ups::SignUps,
};
use crate::whatsapp::{
    Frame, Place, PlaceView,
    links::{
        form::{Form, Progress},
        one::{read_one, read_shown_name},
    },
    parts::{FormFieldEvent, form_page, phone_side_over},
};

/// What the phone beside the form can show.
const OPENS: &str = "opens";
const AFTER: &str = "after";

/// The form of a sign-up link.
pub struct SignUpForm {
    frame: Frame,
    /// The link as it stood before. Missing until the one that is changed was read.
    was: Option<SaveSignupLink>,
    progress: Progress,
    /// Made when the window first draws them.
    fields: Option<(SignUpFields, Vec<Subscription>)>,
    /// The choice of what the phone shows.
    shown: Entity<Segmented>,
    /// The name customers see above the chat.
    business: String,
    is_new: bool,
    _reading: Option<Task<()>>,
    reading_name: Option<Task<()>>,
    _shown: Subscription,
}

impl SignUpForm {
    pub fn new(link: Option<String>, frame: Frame, cx: &mut Context<Self>) -> Self {
        let came = |this: &mut Self, link: Option<SignupLink>, cx: &mut Context<Self>| {
            match link {
                Some(link) => this.was = Some(as_saved(&link)),
                None => this.frame.back(cx),
            }
            cx.notify();
        };
        let name = link.as_ref();
        let reading = name.and_then(|name| read_one::<SignUps, _>(&frame, name, cx, came));
        let shown = cx.new(|cx| {
            let choices = [(OPENS, "The link opens"), (AFTER, "After signing up")];
            let choices = choices.map(|(key, words)| PickChoice::new(key, words));
            let shown = Segmented::new(cx).with_choices(choices.to_vec());
            shown.with_chosen(OPENS).like_field().tall().full()
        });
        Self {
            frame,
            was: None,
            progress: Progress::default(),
            fields: None,
            _shown: cx.subscribe(&shown, |_, _, _: &SegmentedEvent, cx| cx.notify()),
            shown,
            business: String::new(),
            is_new: link.is_none(),
            _reading: reading,
            reading_name: None,
        }
    }

    fn make(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(store) = self.frame.store().map(|store| store.read(cx)) else {
            return;
        };
        let numbers = store.whatsapp().map(|standing| standing.numbers.iter());
        let numbers = numbers.into_iter().flatten().map(|one| one.name.clone());
        let numbers: Vec<String> = numbers.collect();
        let lists = store.lists().iter().map(|list| list.name.clone());
        let lists: Vec<String> = lists.collect();
        if self.is_new && !numbers.is_empty() {
            self.was.get_or_insert(first_link(&numbers, &lists));
        }
        let Some(was) = &self.was else {
            return;
        };
        let fields = SignUpFields::new(was, &numbers, &lists, window, cx);
        let mut heard = Vec::new();
        for (name, field) in &fields.lines {
            heard.push(cx.subscribe(field, |this, field, event, cx| {
                let filled = !field.read(cx).text(cx).is_empty();
                this.touched(name, filled, *event, cx);
            }));
        }
        for (name, area) in &fields.areas {
            heard.push(cx.subscribe(area, |this, area, event, cx| {
                if *event == FormFieldEvent::VariableWanted {
                    return this.add_code(cx);
                }
                let filled = !area.read(cx).text(cx).is_empty();
                this.touched(name, filled, *event, cx);
            }));
        }
        for (name, list) in [(NUMBER, &fields.number), (SAVE_IN, &fields.save_in)] {
            heard.push(cx.subscribe(list, |this, _, event: &PickListEvent, cx| {
                if matches!(event, PickListEvent::Picked(_)) {
                    this.touched(name, true, FormFieldEvent::Changed, cx);
                    this.touched(name, true, FormFieldEvent::Left, cx);
                    this.read_business(cx);
                }
            }));
        }
        // Somebody who writes what comes after signing up sees it on the phone.
        for focus in [MESSAGE, CODE].map(|name| fields.focus(name, cx)) {
            let show = |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                this.show(AFTER, cx);
            };
            heard.extend(focus.map(|focus| cx.on_focus(&focus, window, show)));
        }
        self.fields = Some((fields, heard));
        self.read_business(cx);
        self.check(cx);
        self.ask_workspace(cx);
    }

    fn read_business(&mut self, cx: &mut Context<Self>) {
        let number = Some(self.filled(cx).number);
        self.reading_name = read_shown_name(&self.frame, number, cx, |this, name, cx| {
            this.business = name;
            cx.notify();
        });
    }

    fn show(&mut self, what: &'static str, cx: &mut Context<Self>) {
        let shown = &self.shown;
        shown.update(cx, |shown, cx| shown.set_chosen(Some(what.into()), cx));
        cx.notify();
    }

    fn add_code(&mut self, cx: &mut Context<Self>) {
        if let Some((fields, _)) = &self.fields {
            fields.add_code(cx);
        }
        self.show(AFTER, cx);
    }
}

impl Form for SignUpForm {
    type Saves = SaveSignupLink;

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
        check_signup_link(&self.filled(cx))
    }

    fn field(&self, name: &str, cx: &App) -> Option<FocusHandle> {
        self.fields.as_ref()?.0.focus(name, cx)
    }

    fn mark(&self, cx: &mut Context<Self>) {
        if let Some((fields, _)) = &self.fields {
            fields.mark(&self.progress.mistakes, cx);
        }
    }

    fn filled(&self, cx: &App) -> SaveSignupLink {
        let was = self.was.clone().unwrap_or_default();
        match &self.fields {
            Some((fields, _)) => fields.filled(&was, cx),
            None => was,
        }
    }

    fn saved(&mut self, cx: &mut Context<Self>) {
        let name = self.filled(cx).name;
        self.frame.open(Place::SignUpLink { name }, cx);
    }
}

impl PlaceView for SignUpForm {
    fn buttons(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let words = if self.is_new { "Create link" } else { "Save" };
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

impl Render for SignUpForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.fields.is_none() {
            self.make(window, cx);
        }
        let row = div().flex().flex_1().min_w_0().min_h_0();
        let Some((fields, _)) = &self.fields else {
            return row;
        };
        let signed = self.shown.read(cx).chosen() == Some(AFTER);
        let phone = sign_up_phone(&self.business, &self.filled(cx), signed);
        row.child(form_page().children(fields.sections(&self.progress.mistakes, cx)))
            .child(phone_side_over(phone, self.shown.clone(), cx))
    }
}
