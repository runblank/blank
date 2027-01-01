//! When a number takes calls, and what happens when nobody answers.

use blank_protocol::{
    call,
    whatsapp::{ByName, NumberFound, Part, WhatsAppNews},
};
use blank_theme::ActiveTheme;
use blank_ui::{TextStyles, icons};
use blank_whatsapp::{Refusal, SetCalls, refusals::chats::no_calls_yet};
use gpui::{
    App, Context, Div, Entity, IntoElement, Render, SharedString, Subscription, Task, Window, div,
    prelude::*, px,
};

use crate::whatsapp::{
    Frame, Place, PlaceView,
    call::stopped::stopped,
    parts::{Help, Notice, Switch, When},
    settings::setting_row,
    write::send::run,
};

/// How many people a number can write to in a day before Meta turns on its calls.
const TRUSTED_FROM: u32 = 2_000;

/// The call settings of one number.
pub struct CallSettings {
    frame: Frame,
    number: String,
    /// The number as the server has it. Missing until it was read.
    found: Option<NumberFound>,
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
            found: None,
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
                this.update(cx, |this, cx| {
                    this.take(found.calls.on, cx);
                    this.found = Some(found);
                    cx.notify();
                })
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
}

impl PlaceView for CallSettings {
    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Number) {
            self.read(cx);
        }
    }
}

impl CallSettings {
    /// How many people the number can write to in a day, when Meta allows it no calls for that.
    fn limit(&self) -> Option<u32> {
        let limit = self.found.as_ref()?.number.people_a_day?;
        (limit < TRUSTED_FROM).then_some(limit)
    }

    /// What stands over the settings: where else the calls ring, and what Meta has done.
    fn notices(&self, cx: &App) -> Vec<Notice> {
        let Some(found) = &self.found else {
            return Vec::new();
        };
        let standing = self.frame.store().and_then(|s| s.read(cx).whatsapp());
        let stopped = standing.and_then(|standing| stopped(standing, &self.number));
        let forced = found.calls.voicemail_forced_at;
        let meta = if let Some(limit) = self.limit() {
            let words = no_calls_yet(limit.into()).why;
            Some(Notice::new(words).button(Help::Verify.button(&self.frame)))
        } else if let Some(stopped) = stopped {
            Some(Notice::new(stopped).button(Help::Review.button(&self.frame)))
        } else {
            forced.map(|at| {
                let day = When::at(at).full_date();
                Notice::new(format!(
                    "Meta turned on voicemail for this number on {day} because too many calls \
                     went unanswered."
                ))
            })
        };
        let elsewhere = found.calls.phone_system.as_ref().map(|_| {
            let words = blank_whatsapp::refusals::chats::calls_in_the_phone_system(&self.number);
            Notice::new(words.why).calm().icon(icons::PHONE)
        });
        elsewhere.into_iter().chain(meta).collect()
    }

    /// The company's own phone system, which has a page of its own.
    fn phone_system(&self, cx: &App) -> Div {
        let found = self.found.as_ref();
        let system = found.and_then(|found| found.calls.phone_system.as_ref());
        let (under, button) = match system {
            Some(system) => (format!("{}, port {}", system.server, system.port), "Edit"),
            None => ("Not connected".to_string(), "Connect"),
        };
        let place = Place::PhoneSystem {
            number: self.number.clone(),
        };
        let button = self.frame.opens("phone-system", button, place).plain();
        explained("Phone system", Some(under.into()), button, cx)
    }
}

/// One setting: its name and, at the right, how it is set.
fn row(name: &'static str, set: impl IntoElement, cx: &App) -> Div {
    explained(name, None, set, cx)
}

/// The same with a quiet line under the name.
fn explained(
    name: &'static str,
    under: Option<SharedString>,
    set: impl IntoElement,
    cx: &App,
) -> Div {
    let soft = cx.theme().colors.soft;
    let name = div().text_strong().line_height(px(20.0)).child(name);
    let under = under.map(|under| div().truncate().text_color(soft).child(under));
    setting_row(11.0, cx)
        .child(div().flex_1().min_w_0().child(name).children(under))
        .child(set)
}

impl Render for CallSettings {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let allowed = self.limit().is_none();
        let refused = self.refused.iter();
        let refused = refused.map(|refusal| Notice::new(refusal.why.clone()));
        let notices = self.notices(cx).into_iter().chain(refused).enumerate();
        let notices = notices.map(|(place, notice)| {
            let first = div().when(place > 0, |this| this.mt(px(8.0)));
            first.mb(px(4.0)).child(notice)
        });
        let takes = self.takes.clone().map(|takes| {
            // What is on can still be turned off.
            takes.update(cx, |takes, cx| {
                takes.set_disabled(!allowed && !takes.is_on(), cx)
            });
            row("Take calls in Blank", takes, cx)
        });
        let on = self
            .takes
            .as_ref()
            .is_some_and(|takes| takes.read(cx).is_on());
        div()
            .flex()
            .flex_col()
            .w_full()
            .children(notices)
            .children(takes)
            .children(on.then(|| self.phone_system(cx)))
    }
}
