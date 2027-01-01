//! When a number takes calls, and what happens when nobody answers.

use blank_protocol::{
    call,
    whatsapp::{ByName, Part, WhatsAppNews},
};
use blank_whatsapp::{Refusal, SetCalls, refusals::chats::no_calls_yet};
use gpui::{
    Context, Entity, FontWeight, IntoElement, Render, Subscription, Task, Window, div, prelude::*,
    px,
};

use crate::whatsapp::{
    Frame, PlaceView,
    call::stopped::stopped,
    parts::{Help, Notice, Switch},
    settings::setting_row,
    write::send::run,
};

/// Meta allows calls once a number can write to this many people a day.
const TRUSTED_FROM: u64 = 2_000;

/// The call settings of one number.
pub struct CallSettings {
    frame: Frame,
    number: String,
    /// Whether it takes calls in Blank. Missing until it was read.
    takes: Option<Entity<Switch>>,
    /// What stood in the way of the last change.
    refused: Vec<Refusal>,
    reading: Option<Task<()>>,
    saving: Option<Task<()>>,
    _standing: Option<Subscription>,
}

impl CallSettings {
    pub fn new(number: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let store = frame.store().cloned();
        let mut this = Self {
            frame,
            number,
            takes: None,
            refused: Vec::new(),
            reading: None,
            saving: None,
            _standing: store.map(|store| cx.observe(&store, |_, _, cx| cx.notify())),
        };
        this.read(cx);
        this
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let named = ByName {
            name: self.number.clone(),
        };
        let store = self.frame.store().map(|store| store.read(cx));
        let asked = store.and_then(|store| store.whatsapp_ask::<call::WhatsAppNumber>(named, cx));
        let Some(asked) = asked else {
            return;
        };
        self.reading = Some(cx.spawn(async move |this, cx| {
            if let Ok(Some(found)) = asked.await {
                this.update(cx, |this, cx| this.take(found.calls.on, cx))
                    .ok();
            }
        }));
    }

    /// Takes over what the server says, unless a change is on its way.
    fn take(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.saving.is_some() {
            return;
        }
        if let Some(takes) = &self.takes {
            takes.update(cx, |takes, cx| takes.set_on(on, cx));
            return;
        }
        let takes = cx.new(|cx| Switch::new(on, cx));
        cx.subscribe(&takes, |this, takes, _, cx| {
            let on = takes.read(cx).is_on();
            this.save(on, cx);
        })
        .detach();
        self.takes = Some(takes);
        cx.notify();
    }

    fn save(&mut self, on: bool, cx: &mut Context<Self>) {
        let Some(store) = self.frame.store() else {
            return;
        };
        let change = SetCalls {
            number: self.number.clone(),
            on: Some(on),
            ..SetCalls::default()
        };
        let saved = run::<SetCalls>(store, &change, cx);
        self.saving = Some(cx.spawn(async move |this, cx| {
            let refused = saved.await;
            this.update(cx, |this, cx| {
                this.saving = None;
                if !refused.is_empty() {
                    this.take(!on, cx);
                }
                this.refused = refused;
                cx.notify();
            })
            .ok();
        }));
    }

    /// What Meta doesn't allow yet or has stopped, and whether calls can be turned on.
    fn notice(&self, cx: &Context<Self>) -> (Option<Notice>, bool) {
        let standing = self.frame.store().map(|store| store.read(cx));
        let Some(standing) = standing.and_then(|store| store.whatsapp()) else {
            return (None, true);
        };
        let mut numbers = standing.numbers.iter();
        let number = numbers.find(|number| number.name == self.number);
        let most = number.and_then(|number| number.people_a_day.map(u64::from));
        if let Some(most) = most.filter(|most| *most < TRUSTED_FROM) {
            let verify = Help::Verify.button(&self.frame);
            return (
                Some(Notice::new(no_calls_yet(most).why).button(verify)),
                false,
            );
        }
        let stopped = stopped(standing, &self.number).map(|words| {
            let review = Help::Review.button(&self.frame);
            Notice::new(words).button(review)
        });
        (stopped, true)
    }
}

impl PlaceView for CallSettings {
    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Number) {
            self.read(cx);
        }
    }
}

impl Render for CallSettings {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (notice, allowed) = self.notice(cx);
        let refused = self.refused.iter();
        let refused = refused.map(|refusal| Notice::new(refusal.why.clone()));
        let notices: Vec<Notice> = notice.into_iter().chain(refused).collect();
        let takes = self.takes.clone().map(|takes| {
            // What is on can still be turned off.
            takes.update(cx, |takes, cx| {
                takes.set_disabled(!allowed && !takes.is_on(), cx)
            });
            let name = div().flex_1().min_w_0().font_weight(FontWeight::MEDIUM);
            setting_row(11.0, cx)
                .child(name.child("Take calls in Blank"))
                .child(takes)
        });
        div()
            .flex()
            .flex_col()
            .w_full()
            .children(
                notices
                    .into_iter()
                    .map(|notice| div().mb(px(4.0)).child(notice)),
            )
            .children(takes)
    }
}
