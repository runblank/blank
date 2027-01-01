//! The Links tab: links with their codes, ad greetings and sign-up links.

pub mod address;
pub mod code;
pub mod commands;
pub mod finder;
pub mod form;
pub mod greeting;
pub mod greeting_fields;
pub mod greeting_form;
pub mod link;
mod link_actions;
pub mod link_fields;
pub mod link_form;
pub mod list;
pub mod new_chat_fields;
pub mod new_chats;
pub mod one;
pub mod question;
pub mod questions;
pub mod rows;

use blank_protocol::whatsapp::WhatsAppNews;
use blank_ui::{PickChoice, Segmented, SegmentedEvent, icons};
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, IntoElement, Render, Subscription,
    Window, div, prelude::*,
};

use self::{
    list::KeptList,
    rows::{Greetings, Links},
};
use crate::{
    list_choices::grouped,
    whatsapp::{Frame, LinksPart, Place, PlaceView, offers::sign_ups::SignUps},
};

/// The lists of the tab: what each one is called, and its key in the choice between them.
const PARTS: [(LinksPart, &str, &str); 3] = [
    (LinksPart::Links, "links", "Links"),
    (LinksPart::Greetings, "greetings", "Ad greetings"),
    (LinksPart::SignUps, "sign-ups", "Sign-up links"),
];

/// All links, ad greetings or sign-up links.
pub struct LinksView {
    part: LinksPart,
    frame: Frame,
    /// Made when the tab is drawn first, because they belong to a window.
    lists: Option<Lists>,
    /// The place whose side panel is open.
    beside: Option<Place>,
}

/// The choice between the lists, and the lists.
struct Lists {
    switch: Entity<Segmented>,
    links: Entity<KeptList<Links>>,
    greetings: Entity<KeptList<Greetings>>,
    sign_ups: Entity<KeptList<SignUps>>,
    _heard: Vec<Subscription>,
}

impl LinksView {
    pub fn new(part: LinksPart, frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self {
            part,
            frame,
            lists: None,
            beside: None,
        }
    }

    fn make(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let choices = PARTS.map(|(_, key, title)| PickChoice::new(key, title));
        let switch = cx.new(|cx| {
            let switch = Segmented::new(cx).like_field();
            switch.with_choices(choices.to_vec())
        });
        let picked = |this: &mut Self, _, event: &SegmentedEvent, cx: &mut Context<Self>| {
            let SegmentedEvent::Picked(key) = event;
            if let Some((part, ..)) = PARTS.iter().find(|(_, known, _)| key == known) {
                this.frame.open(Place::Links { part: *part }, cx);
            }
        };
        let mut heard = vec![cx.subscribe(&switch, picked)];
        if let Some(store) = self.frame.store() {
            heard.push(cx.observe(store, |this, _, cx| this.count(cx)));
        }
        let (frame, choice) = (self.frame.clone(), switch.clone());
        let links = cx.new(|cx| KeptList::new(frame, choice, window, cx));
        let (frame, choice) = (self.frame.clone(), switch.clone());
        let greetings = cx.new(|cx| KeptList::new(frame, choice, window, cx));
        let (frame, choice) = (self.frame.clone(), switch.clone());
        let sign_ups = cx.new(|cx| KeptList::new(frame, choice, window, cx));
        self.lists = Some(Lists {
            switch,
            links,
            greetings,
            sign_ups,
            _heard: heard,
        });
        self.choose(cx);
        self.count(cx);
        self.show_beside(cx);
        // The keys go through the rows from the start.
        if let Some(keys) = self.keyboard(cx) {
            window.focus(&keys, cx);
        }
    }

    /// Marks the list that is shown in the choice.
    fn choose(&self, cx: &mut Context<Self>) {
        let key = PARTS.iter().find(|(part, ..)| *part == self.part);
        if let (Some(lists), Some((_, key, _))) = (&self.lists, key) {
            let switch = &lists.switch;
            switch.update(cx, |switch, cx| switch.set_chosen(Some((*key).into()), cx));
        }
    }

    /// Says behind each list how many it holds.
    fn count(&self, cx: &mut Context<Self>) {
        let Some((store, lists)) = self.frame.store().zip(self.lists.as_ref()) else {
            return;
        };
        let counts = store.read(cx).whatsapp_counts();
        lists.switch.update(cx, |switch, cx| {
            for (part, key, _) in PARTS {
                let many = match part {
                    LinksPart::Links => counts.links,
                    LinksPart::Greetings => counts.ad_greetings,
                    LinksPart::SignUps => counts.signup_links,
                };
                switch.set_count(key, Some(grouped(many).into()), cx);
            }
        });
    }

    /// Tells each list which of its rows has its side panel open.
    fn show_beside(&self, cx: &mut Context<Self>) {
        let Some(lists) = &self.lists else {
            return;
        };
        let (mut link, mut greeting, mut sign_up) = (None, None, None);
        match &self.beside {
            Some(Place::Link { name }) => link = Some(name.clone()),
            Some(Place::Greeting { name }) => greeting = Some(name.clone()),
            Some(Place::SignUpLink { name }) => sign_up = Some(name.clone()),
            _ => {}
        }
        let (links, greetings) = (&lists.links, &lists.greetings);
        links.update(cx, |links, cx| links.set_beside(link, cx));
        greetings.update(cx, |greetings, cx| greetings.set_beside(greeting, cx));
        let sign_ups = &lists.sign_ups;
        sign_ups.update(cx, |sign_ups, cx| sign_ups.set_beside(sign_up, cx));
    }
}

impl PlaceView for LinksView {
    fn buttons(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> Vec<AnyElement> {
        let button = match self.part {
            LinksPart::Links => {
                let form = Place::LinkForm { link: None };
                self.frame.opens("create-link", "Create link", form)
            }
            LinksPart::Greetings => {
                let form = Place::GreetingForm { greeting: None };
                self.frame.opens("create-greeting", "Create greeting", form)
            }
            LinksPart::SignUps => {
                let form = Place::SignUpForm { link: None };
                self.frame
                    .opens("create-sign-up", "Create sign-up link", form)
            }
        };
        vec![button.icon(icons::PLUS).into_any_element()]
    }

    fn go(&mut self, place: &Place, cx: &mut Context<Self>) {
        if let Place::Links { part } = place {
            self.part = *part;
            self.choose(cx);
            cx.notify();
        }
    }

    fn beside(&mut self, side: Option<&Place>, cx: &mut Context<Self>) {
        self.beside = side.cloned();
        self.show_beside(cx);
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if let Some(lists) = &self.lists {
            lists.links.update(cx, |links, cx| links.heard(news, cx));
            lists.greetings.update(cx, |list, cx| list.heard(news, cx));
            lists.sign_ups.update(cx, |list, cx| list.heard(news, cx));
        }
    }

    fn keyboard(&self, cx: &App) -> Option<FocusHandle> {
        let lists = self.lists.as_ref()?;
        match self.part {
            LinksPart::Links => Some(lists.links.focus_handle(cx)),
            LinksPart::Greetings => Some(lists.greetings.focus_handle(cx)),
            LinksPart::SignUps => Some(lists.sign_ups.focus_handle(cx)),
        }
    }
}

impl Render for LinksView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.lists.is_none() {
            self.make(window, cx);
        }
        let shown = self.lists.as_ref().map(|lists| match self.part {
            LinksPart::Links => lists.links.clone().into_any_element(),
            LinksPart::Greetings => lists.greetings.clone().into_any_element(),
            LinksPart::SignUps => lists.sign_ups.clone().into_any_element(),
        });
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .children(shown)
    }
}
