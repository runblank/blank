//! The row above the bar while a call rings or goes on, over every screen of Blank.

use std::{collections::HashSet, time::Duration};

use blank_protocol::whatsapp::{CallNow, Ringing};
use blank_ui::{Button, ButtonVariant, icons};
use gpui::{
    AnyElement, Context, Entity, EventEmitter, IntoElement, Render, Subscription, Task, Window, div,
};

use super::row::{Sign, call_row};
use crate::{
    cloud_file::now_secs,
    whatsapp::{
        Frame, Place,
        call_sound::{CallSound, Problem, Stage, Trouble},
        parts::{when::running, written_phone},
        write::send::did_not_work,
    },
};

/// Nobody lets it ring longer. It only takes so long when the server is gone.
const LONGEST_RING: Duration = Duration::from_secs(120);

/// How often the time of a call is looked at.
const CLOCK: Duration = Duration::from_millis(500);

/// What the row has to tell the person, where the row itself has no place for it.
#[derive(Clone, PartialEq, Eq)]
pub enum CallBarEvent {
    /// Why there is no call, in words.
    Failed(String),
    /// Blank may not use the microphone.
    MicrophoneOff,
}

/// The call of this window.
pub struct CallBar {
    frame: Frame,
    sound: Option<Entity<CallSound>>,
    shown: Option<Shown>,
    /// The chat that is open in the window.
    open_chat: Option<String>,
    /// The calls that no longer ring in this window.
    quiet: HashSet<String>,
    /// What was told last of the call that came to nothing.
    told: Option<CallBarEvent>,
    /// Stops the row when it has rung for too long.
    rings: Option<Task<()>>,
    /// Counts the time of the call.
    clock: Option<Task<()>>,
    _heard: Vec<Subscription>,
}

/// What the row shows.
#[derive(Clone, PartialEq, Eq)]
struct Shown {
    call: String,
    chat: String,
    name: String,
    /// The number of the business.
    number: String,
    stands: Stands,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stands {
    /// It waits for somebody to take it.
    Rings,
    /// It was made here, and the other person hasn't taken it yet.
    Calls,
    /// It was taken and is being connected.
    Connects,
    /// The two have talked since this moment.
    Talks { since: i64 },
}

impl Shown {
    fn ringing(ring: &Ringing, stands: Stands) -> Self {
        Self {
            call: ring.call.clone(),
            chat: ring.chat.clone(),
            name: name(&ring.person, ring.phone.as_deref()),
            number: ring.number.clone(),
            stands,
        }
    }

    fn going_on(now: &CallNow, stage: Stage) -> Self {
        Self {
            call: now.call.clone(),
            chat: now.chat.clone(),
            name: name(&now.person, now.phone.as_deref()),
            number: now.number.clone(),
            stands: match stage {
                Stage::Talking { since } => Stands::Talks { since },
                _ if now.from_customer => Stands::Connects,
                _ => Stands::Calls,
            },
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

impl EventEmitter<CallBarEvent> for CallBar {}

impl CallBar {
    pub fn new(frame: Frame, cx: &mut Context<Self>) -> Self {
        let sound = CallSound::shared(cx);
        let mut heard = Vec::new();
        if let Some(store) = frame.store() {
            heard.push(cx.observe(store, |this, _, cx| this.follow(cx)));
        }
        if let Some(sound) = &sound {
            heard.push(cx.observe(sound, |this, _, cx| {
                this.follow(cx);
                this.tell_trouble(cx);
            }));
        }
        let mut this = Self {
            frame,
            sound,
            shown: None,
            open_chat: None,
            quiet: HashSet::new(),
            told: None,
            rings: None,
            clock: None,
            _heard: heard,
        };
        this.follow(cx);
        this
    }

    /// Whether a call rings or goes on, so that the row shows.
    pub fn shows(&self) -> bool {
        self.shown.is_some()
    }

    /// Takes which chat is open in the window. Its row then doesn't lead there.
    pub fn set_open_chat(&mut self, chat: Option<String>) {
        self.open_chat = chat;
    }

    /// Takes over how the calls stand.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let shown = self.what_shows(cx);
        if self.shown == shown {
            return;
        }
        self.shown = shown;
        let stands = self.shown.as_ref().map(|shown| shown.stands);
        self.clock = matches!(stands, Some(Stands::Talks { .. })).then(|| {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(CLOCK).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        return;
                    }
                }
            })
        });
        let rings = self
            .shown
            .iter()
            .find(|shown| shown.stands == Stands::Rings);
        let call = rings.map(|shown| shown.call.clone());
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

    /// The call this person is on, or else the one that rings.
    fn what_shows(&mut self, cx: &Context<Self>) -> Option<Shown> {
        let waiting = self.waiting(cx);
        self.quiet
            .retain(|call| waiting.iter().any(|ring| ring.call == *call));
        let first = waiting.iter().find(|ring| !self.quiet.contains(&ring.call));
        let sound = self.sound.as_ref().map(|sound| sound.read(cx));
        let Some((sound, stage)) = sound.and_then(|sound| Some((sound, sound.stage()?))) else {
            return first.map(|ring| Shown::ringing(ring, Stands::Rings));
        };
        match (sound.now(), &self.shown) {
            (Some(now), _) => Some(Shown::going_on(now, stage)),
            // The server hasn't said yet how it stands. It is the one that rang here.
            (None, Some(shown)) => Some(Shown {
                stands: Stands::Connects,
                ..shown.clone()
            }),
            (None, None) => None,
        }
    }

    /// Tells what was wrong with a call, once.
    fn tell_trouble(&mut self, cx: &mut Context<Self>) {
        let trouble = self
            .sound
            .as_ref()
            .and_then(|sound| sound.read(cx).trouble());
        let told = match trouble {
            Some(Trouble::Refused(reasons)) => {
                let reasons: Vec<&str> = reasons.iter().map(|one| one.why.as_str()).collect();
                Some(CallBarEvent::Failed(reasons.join(" ")))
            }
            Some(Trouble::Sound(Problem::Refused | Problem::NoMicrophone)) => {
                Some(CallBarEvent::MicrophoneOff)
            }
            Some(Trouble::Sound(Problem::Lost)) => Some(CallBarEvent::Failed(did_not_work().why)),
            Some(Trouble::Sound(Problem::NoLoudspeaker) | Trouble::Elsewhere) | None => None,
        };
        if self.told != told {
            self.told = told;
            if let Some(told) = &self.told {
                cx.emit(told.clone());
            }
        }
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

    fn end(&mut self, cx: &mut Context<Self>) {
        if let (Some(shown), Some(sound)) = (&self.shown, &self.sound) {
            let call = shown.call.clone();
            sound.update(cx, |sound, cx| sound.hang_up(cx));
            self.silence(call, cx);
        }
    }

    fn buttons(&self, shown: &Shown, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if shown.stands == Stands::Rings {
            let decline = Button::new("decline-call", "Decline")
                .plain()
                .on_click(cx.listener(|this, _, _, cx| this.decline(cx)));
            let answer = Button::new("answer-call", "Answer")
                .variant(ButtonVariant::Answer)
                .icon(icons::PHONE)
                .on_click(cx.listener(|this, _, _, cx| this.answer(cx)));
            return vec![decline.into_any_element(), answer.into_any_element()];
        }
        let leads = self.open_chat.as_ref() != Some(&shown.chat);
        let place = Place::Chats {
            chat: Some(shown.chat.clone()),
        };
        let chat = leads.then(|| {
            self.frame
                .opens("open-call-chat", "Open chat", place)
                .quiet()
        });
        let end = Button::new("end-call", "End")
            .variant(ButtonVariant::End)
            .icon(icons::PHONE_OFF)
            .on_click(cx.listener(|this, _, _, cx| this.end(cx)));
        let chat = chat.into_iter().map(IntoElement::into_any_element);
        chat.chain([end.into_any_element()]).collect()
    }
}

impl Render for CallBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(shown) = self.shown.clone() else {
            return div();
        };
        let number = &shown.number;
        let (sign, line, time) = match shown.stands {
            Stands::Rings => (Sign::Rings, format!("is calling {number}"), None),
            Stands::Calls => (Sign::Calls, format!("Calling from {number}"), None),
            Stands::Connects => (Sign::Talks, number.clone(), None),
            Stands::Talks { since } => {
                let seconds = now_secs().saturating_sub(since.max(0) as u64);
                (Sign::Talks, number.clone(), Some(running(seconds)))
            }
        };
        let buttons = self.buttons(&shown, cx);
        call_row(sign, shown.name.into(), line, time, buttons, cx)
    }
}
