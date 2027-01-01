//! The row above the bar while a call rings or goes on, over every screen of Blank.

use std::{collections::HashSet, time::Duration};

use blank_protocol::whatsapp::Ringing;
use blank_ui::{Button, ButtonVariant, icons};
use gpui::{AnyElement, Context, Entity, IntoElement, Render, Subscription, Task, Window, div};

use super::row::call_row;
use crate::whatsapp::{Frame, call_sound::CallSound, parts::written_phone};

/// Nobody lets it ring longer. It only takes so long when the server is gone.
const LONGEST_RING: Duration = Duration::from_secs(120);

/// The call of this window.
pub struct CallBar {
    frame: Frame,
    sound: Option<Entity<CallSound>>,
    shown: Option<Shown>,
    /// The calls that no longer ring in this window.
    quiet: HashSet<String>,
    /// Stops the row when it has rung for too long.
    rings: Option<Task<()>>,
    _heard: Vec<Subscription>,
}

/// What the row shows.
#[derive(Clone, PartialEq, Eq)]
struct Shown {
    call: String,
    name: String,
    /// The number of the business.
    number: String,
}

impl Shown {
    fn ringing(ring: &Ringing) -> Self {
        Self {
            call: ring.call.clone(),
            name: name(&ring.person, ring.phone.as_deref()),
            number: ring.number.clone(),
        }
    }
}

/// The name of somebody, or their phone number when only that is known.
fn name(person: &str, phone: Option<&str>) -> String {
    match person {
        "" => phone.map(written_phone).unwrap_or_default(),
        person => person.to_string(),
    }
}

impl CallBar {
    pub fn new(frame: Frame, cx: &mut Context<Self>) -> Self {
        let sound = CallSound::shared(cx);
        let mut heard = Vec::new();
        if let Some(store) = frame.store() {
            heard.push(cx.observe(store, |this, _, cx| this.follow(cx)));
        }
        if let Some(sound) = &sound {
            heard.push(cx.observe(sound, |this, _, cx| this.follow(cx)));
        }
        let mut this = Self {
            frame,
            sound,
            shown: None,
            quiet: HashSet::new(),
            rings: None,
            _heard: heard,
        };
        this.follow(cx);
        this
    }

    /// Whether a call rings or goes on, so that the row shows.
    pub fn shows(&self) -> bool {
        self.shown.is_some()
    }

    /// Takes over how the calls stand.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let shown = self.what_shows(cx);
        if self.shown == shown {
            return;
        }
        self.shown = shown;
        let call = self.shown.as_ref().map(|shown| shown.call.clone());
        self.rings = call.map(|call| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(LONGEST_RING).await;
                this.update(cx, |this, cx| this.silence(call, cx)).ok();
            })
        });
        cx.notify();
    }

    /// Lets a call no longer ring in this window.
    fn silence(&mut self, call: String, cx: &mut Context<Self>) {
        self.quiet.insert(call);
        self.follow(cx);
    }

    /// The calls that wait for somebody, the one that has waited longest first.
    fn waiting(&self, cx: &Context<Self>) -> Vec<Ringing> {
        let standing = self
            .frame
            .store()
            .and_then(|store| store.read(cx).whatsapp());
        let mut waiting = standing.map(|now| now.ringing.clone()).unwrap_or_default();
        waiting.sort_by_key(|ring| ring.since);
        waiting
    }

    /// The call that rings, unless this person is on one.
    fn what_shows(&mut self, cx: &Context<Self>) -> Option<Shown> {
        let waiting = self.waiting(cx);
        self.quiet
            .retain(|call| waiting.iter().any(|ring| ring.call == *call));
        let sound = self.sound.as_ref();
        if sound.is_some_and(|sound| sound.read(cx).stage().is_some()) {
            return None;
        }
        let first = waiting.iter().find(|ring| !self.quiet.contains(&ring.call));
        first.map(Shown::ringing)
    }

    fn answer(&mut self, cx: &mut Context<Self>) {
        if let (Some(shown), Some(sound)) = (&self.shown, &self.sound) {
            let call = shown.call.clone();
            sound.update(cx, |sound, cx| sound.take(call, cx));
        }
    }

    fn decline(&mut self, cx: &mut Context<Self>) {
        if let (Some(shown), Some(sound)) = (&self.shown, &self.sound) {
            let call = shown.call.clone();
            sound.update(cx, |sound, cx| sound.decline(call.clone(), cx));
            self.silence(call, cx);
        }
    }

    fn buttons(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let decline = Button::new("decline-call", "Decline")
            .plain()
            .on_click(cx.listener(|this, _, _, cx| this.decline(cx)));
        let answer = Button::new("answer-call", "Answer")
            .variant(ButtonVariant::Answer)
            .icon(icons::PHONE)
            .on_click(cx.listener(|this, _, _, cx| this.answer(cx)));
        vec![decline.into_any_element(), answer.into_any_element()]
    }
}

impl Render for CallBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(shown) = self.shown.clone() else {
            return div();
        };
        let line = format!("is calling {}", shown.number);
        call_row(shown.name.into(), line, self.buttons(cx), cx)
    }
}
