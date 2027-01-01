//! Choosing who gets a campaign.

mod filters;
mod lists;
mod people;
mod rows;
mod ticks;

use std::collections::BTreeMap;

use blank_core::ListSummary;
use blank_protocol::{
    Nothing, call,
    whatsapp::{AudienceList, TemplateOf},
};
use blank_theme::ActiveTheme;
use blank_ui::Button;
use blank_whatsapp::ValueFrom;
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, IntoElement, Render, Subscription,
    Task, Window, div, prelude::*, px,
};

pub use self::filters::{picked, value_words};
use self::people::People;
use super::{chosen::Chosen, first_number, people_words::summary};
use crate::whatsapp::{
    Frame, Place, PlaceView,
    parts::{Dialog, ask},
};

/// What people are chosen for.
#[derive(Clone, Default)]
pub struct AudienceFor {
    /// The name of the number it goes out from, and the template. Both decide who is left out.
    pub number: String,
    pub template: Option<TemplateOf>,
    /// Who is chosen already.
    pub chosen: Option<Chosen>,
    /// The columns of their list that the template takes something from.
    pub values: BTreeMap<String, ValueFrom>,
}

impl AudienceFor {
    /// Who is chosen already, when they are from this list.
    fn chosen_in(&self, list: &str) -> Option<&Chosen> {
        self.chosen.as_ref().filter(|chosen| chosen.list == list)
    }
}

/// People were chosen. The window closes by itself.
pub struct AudienceTaken(pub Box<Chosen>);

/// The window that chooses people from the lists.
pub struct Audience {
    frame: Frame,
    focus: FocusHandle,
    why: AudienceFor,
    /// The lists with phone numbers. Missing until they were read.
    lists: Option<Vec<AudienceList>>,
    /// The workspace's lists when those were read.
    seen: Vec<ListSummary>,
    /// It needs a window, so it is made when it is first drawn.
    people: Option<(Entity<People>, Subscription)>,
    reading: Option<Task<()>>,
    _lists_change: Option<Subscription>,
}

impl EventEmitter<AudienceTaken> for Audience {}

impl Audience {
    pub fn new(frame: Frame, cx: &mut Context<Self>) -> Self {
        let why = AudienceFor {
            number: first_number(&frame, cx),
            ..AudienceFor::default()
        };
        Self::choose(why, frame, cx)
    }

    /// The window for a campaign that is being written.
    pub fn choose(why: AudienceFor, frame: Frame, cx: &mut Context<Self>) -> Self {
        let store = frame.store().cloned();
        let change = store.map(|store| {
            cx.observe(&store, |this, store, cx| {
                if store.read(cx).lists() != this.seen {
                    this.read(cx);
                }
                if this.why.number.is_empty() {
                    cx.notify();
                }
            })
        });
        let mut this = Self {
            frame,
            focus: cx.focus_handle(),
            why,
            lists: None,
            seen: Vec::new(),
            people: None,
            reading: None,
            _lists_change: change,
        };
        this.read(cx);
        this
    }

    /// Reads which lists have phone numbers.
    fn read(&mut self, cx: &mut Context<Self>) {
        if let Some(store) = self.frame.store() {
            self.seen = store.read(cx).lists().to_vec();
        }
        let asked = ask::<call::WhatsAppAudienceLists, _>(
            &self.frame,
            Nothing {},
            cx,
            |this, lists, cx| {
                this.lists = Some(lists);
                cx.notify();
            },
        );
        self.reading = asked;
    }

    fn people(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<People>> {
        if let Some((people, _)) = &self.people {
            return Some(people.clone());
        }
        if self.why.number.is_empty() {
            // Who gets it is only known for a number.
            self.why.number = first_number(&self.frame, cx);
        }
        let lists = self
            .lists
            .as_ref()
            .filter(|_| !self.why.number.is_empty())?;
        let chosen = self.why.chosen.as_ref();
        let chosen = chosen.and_then(|chosen| lists.iter().find(|list| list.list == chosen.list));
        let list = chosen.or(lists.first())?.clone();
        let (frame, why) = (self.frame.clone(), self.why.clone());
        let people = cx.new(|cx| People::new(list, why, frame, window, cx));
        if self.focus.is_focused(window) {
            window.focus(&people.focus_handle(cx), cx);
        }
        let drawn = cx.observe(&people, |_, _, cx| cx.notify());
        self.people = Some((people.clone(), drawn));
        Some(people)
    }

    fn take(&mut self, cx: &mut Context<Self>) {
        let people = self.people.as_ref().map(|(people, _)| people.read(cx));
        if let Some(chosen) = people.and_then(|people| people.chosen(cx)) {
            cx.emit(AudienceTaken(Box::new(chosen)));
            self.frame.close_dialog(cx);
        }
    }

    /// None of the lists has a phone number. What to ask for can be asked in the bar.
    fn has_no_list(&self) -> bool {
        self.lists.as_ref().is_some_and(Vec::is_empty)
    }
}

impl PlaceView for Audience {
    fn keyboard(&self, cx: &App) -> Option<FocusHandle> {
        let people = self.people.as_ref();
        Some(people.map_or_else(|| self.focus.clone(), |(people, _)| people.focus_handle(cx)))
    }

    fn keeps_bar(&self, _cx: &App) -> bool {
        self.has_no_list()
    }
}

impl Render for Audience {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        let dialog = Dialog::new(Place::Audience.title(), &self.focus, move |_, cx| {
            frame.close_dialog(cx);
        });
        if self.has_no_list() {
            return dialog.small().child(
                div()
                    .pt(px(2.0))
                    .px(px(20.0))
                    .pb(px(20.0))
                    .line_height(px(20.0))
                    .child(
                        "None of your lists has a phone number column yet. Ask in the bar below \
                         to add one or to import a spreadsheet.",
                    ),
            );
        }
        let people = self.people(window, cx);
        let said = people.as_ref().and_then(|people| people.read(cx).summary());
        let nobody = said.as_ref().is_none_or(|(number, _)| *number == 0);
        let words = said.map(|(number, rest)| summary(number, rest, cx));
        let nav = people.as_ref().map(|people| self.nav(people, cx));
        let frame = self.frame.clone();
        dialog
            .size(1040.0, 600.0)
            .lift(18.0)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .children(nav)
                    .children(people),
            )
            .footer(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(cx.theme().colors.soft)
                    .children(words),
            )
            .footer(
                Button::new("audience-cancel", "Cancel")
                    .plain()
                    .on_click(move |_, _, cx| frame.close_dialog(cx)),
            )
            .footer(
                Button::new("audience-use", "Use audience")
                    .disabled(nobody)
                    .on_click(cx.listener(|this, _, _, cx| this.take(cx))),
            )
    }
}
