//! The call of this computer: its sound, and the steps of the server that go with it. A person
//! is on one call at a time, so every window shares this one.
//!
//! The server and Meta agree on how a call is connected, and this only passes on what they say.
//! The voices go between this computer and Meta.

use std::{
    collections::{HashSet, VecDeque},
    sync::mpsc::{self, Receiver},
    time::Duration,
};

use blank_call::{Call, Event, Ringing};
use blank_protocol::{
    call::{WhatsAppCallNow, WhatsAppCallStep},
    whatsapp::{CallNow, CallOf, CallState, CallStep, CallStepped, Part},
};
use blank_whatsapp::Refusal;
use gpui::{App, AppContext, AsyncApp, Context, Entity, Global, Subscription, Task, WeakEntity};

pub use blank_call::Problem;

use super::write::send::did_not_work;
use crate::store::{Store, StoreEvent};

/// How often what the sound tells is taken over.
const LISTEN: Duration = Duration::from_millis(20);

/// Nobody lets it ring longer. It only takes so long when the server is gone.
const LONGEST_RING: Duration = Duration::from_secs(120);

/// How long the server has to say that the other person hung up, when the connection ends. Only
/// then is it known that nothing is wrong.
const GOODBYE: Duration = Duration::from_secs(3);

/// The call of this computer, when there is one, and the sound of those that ring.
pub struct CallSound {
    store: Entity<Store>,
    current: Option<Current>,
    trouble: Option<Trouble>,
    /// The calls that no longer ring here, because the person has done something about them.
    quiet: HashSet<String>,
    ringing: Option<(Ringing, Task<()>)>,
    /// Counts the calls, so that an answer for an earlier one is known.
    number: u64,
    _store: [Subscription; 2],
}

/// The call that goes on.
struct Current {
    wish: Wish,
    sound: Call,
    /// How it stands by the server. Missing until it has said.
    now: Option<CallNow>,
    /// Meta's words about its sound were handed on.
    met: bool,
    /// The steps that wait for the one that is under way.
    steps: VecDeque<CallStep>,
    asking: bool,
    _listening: Task<()>,
}

/// What the person wants.
#[derive(Clone)]
enum Wish {
    Take(String),
    Make(String),
}

/// How far the call of this computer is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// It is being connected.
    Connecting,
    /// It rings at the other person.
    Ringing,
    /// The two hear each other since this moment.
    Talking { since: i64 },
}

/// What is wrong with a call, or why there is none any more.
#[derive(Clone)]
pub enum Trouble {
    /// The sound. With [`Problem::NoMicrophone`] and [`Problem::NoLoudspeaker`] a call that is
    /// connected goes on.
    Sound(Problem),
    /// Somebody else of the team has taken it.
    Elsewhere,
    /// Why it was not done, in words.
    Refused(Vec<Refusal>),
}

impl CallSound {
    fn new(store: Entity<Store>, cx: &mut Context<Self>) -> Self {
        let standing = cx.observe(&store, |this, _, cx| this.follow_ringing(cx));
        let news = cx.subscribe(&store, |this, _, event: &StoreEvent, cx| {
            if let StoreEvent::WhatsApp(news) = event
                && news.parts.contains(&Part::Calls)
            {
                this.ask_how_it_stands(cx);
            }
        });
        Self {
            store,
            current: None,
            trouble: None,
            quiet: HashSet::new(),
            ringing: None,
            number: 0,
            _store: [standing, news],
        }
    }

    /// The one every window shares, once `open_shared` has run.
    pub fn shared(cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<SharedSound>()
            .map(|shared| shared.0.clone())
    }

    /// How far the call of this computer is, or `None` without one.
    pub fn stage(&self) -> Option<Stage> {
        let current = self.current.as_ref()?;
        Some(match current.now.as_ref().map(|now| now.state) {
            Some(CallState::Talking { since }) => Stage::Talking { since },
            Some(CallState::Ringing) if matches!(current.wish, Wish::Make(_)) => Stage::Ringing,
            _ => Stage::Connecting,
        })
    }

    /// The call as the server knows it. A call that is made is missing until it has one.
    pub fn now(&self) -> Option<&CallNow> {
        self.current.as_ref()?.now.as_ref()
    }

    /// What is wrong now, or why the last call came to nothing. A new call forgets it.
    pub fn trouble(&self) -> Option<&Trouble> {
        self.trouble.as_ref()
    }

    /// Whether the other person doesn't hear this one.
    pub fn is_muted(&self) -> bool {
        self.current
            .as_ref()
            .is_some_and(|current| current.sound.is_muted())
    }

    /// How loud this person is now, from 0 to 1. Ask again with each picture that shows it.
    pub fn level(&self) -> f32 {
        self.current
            .as_ref()
            .map_or(0.0, |current| current.sound.level())
    }

    /// Takes a call that rings.
    pub fn take(&mut self, call: String, cx: &mut Context<Self>) {
        self.begin(Wish::Take(call), cx);
    }

    /// Calls the person of a chat.
    pub fn make(&mut self, chat: String, cx: &mut Context<Self>) {
        self.begin(Wish::Make(chat), cx);
    }

    /// Keeps this person from being heard, or lets them be heard again.
    pub fn mute(&mut self, muted: bool, cx: &mut Context<Self>) {
        if let Some(current) = &self.current {
            current.sound.mute(muted);
            cx.notify();
        }
    }

    /// Ends the call of this computer.
    pub fn hang_up(&mut self, cx: &mut Context<Self>) {
        self.end_here(None, cx);
    }

    /// Declines a call that rings.
    pub fn decline(&mut self, call: String, cx: &mut Context<Self>) {
        self.quiet.insert(call.clone());
        self.follow_ringing(cx);
        self.end(call, cx);
    }

    fn begin(&mut self, wish: Wish, cx: &mut Context<Self>) {
        if self.current.is_some() {
            return;
        }
        if let Wish::Take(call) = &wish {
            self.quiet.insert(call.clone());
        }
        self.trouble = None;
        self.number += 1;
        let (tell, told) = mpsc::channel();
        let sound = Call::open(move |event| {
            tell.send(event).ok();
        });
        self.current = Some(Current {
            wish,
            sound,
            now: None,
            met: false,
            steps: VecDeque::new(),
            asking: false,
            _listening: cx.spawn(async move |this, cx| listen(&this, &told, cx).await),
        });
        self.follow_ringing(cx);
        cx.notify();
    }

    fn heard(&mut self, event: Event, cx: &mut Context<Self>) {
        let Some(current) = &self.current else {
            return;
        };
        let begun = current.now.is_some();
        match (event, &current.wish) {
            (Event::Ready, Wish::Take(call)) => {
                let call = call.clone();
                self.step(CallStep::Take { call }, cx);
            }
            (Event::Ready, Wish::Make(_)) => current.sound.make(),
            (Event::Ours(sound), Wish::Make(chat)) => {
                let chat = chat.clone();
                self.step(CallStep::Make { chat, sound }, cx);
            }
            (Event::Ours(sound), Wish::Take(call)) => {
                let call = call.clone();
                self.step(CallStep::Answer { call, sound }, cx);
            }
            (Event::Connected, Wish::Take(call)) => {
                let call = call.clone();
                self.step(CallStep::Connected { call }, cx);
            }
            (Event::Connected, Wish::Make(_)) => {}
            (Event::Problem(None), _) => {
                self.trouble = None;
                cx.notify();
            }
            (Event::Problem(Some(problem)), _) => {
                let trouble = Some(Trouble::Sound(problem));
                match problem {
                    Problem::Lost => self.end_soon(trouble, cx),
                    // Without a microphone a call doesn't even begin.
                    Problem::Refused => self.end_here(trouble, cx),
                    Problem::NoMicrophone if !begun => self.end_here(trouble, cx),
                    Problem::NoMicrophone | Problem::NoLoudspeaker => {
                        self.trouble = trouble;
                        cx.notify();
                    }
                }
            }
        }
    }

    /// Asks the server for a step, after the ones before it.
    fn step(&mut self, step: CallStep, cx: &mut Context<Self>) {
        if let Some(current) = &mut self.current {
            current.steps.push_back(step);
            self.ask_next(cx);
        }
    }

    fn ask_next(&mut self, cx: &mut Context<Self>) {
        let Some(current) = self.current.as_mut().filter(|current| !current.asking) else {
            return;
        };
        let Some(step) = current.steps.pop_front() else {
            return;
        };
        current.asking = true;
        let number = self.number;
        let asked = self.store.read(cx);
        let asked = asked.whatsapp_ask::<WhatsAppCallStep>(step, cx);
        // The answer is waited for even when the person hangs up meanwhile: only then is it
        // known which call to end.
        cx.spawn(async move |this, cx| {
            let answer = match asked {
                Some(asked) => asked.await.ok(),
                None => None,
            };
            this.update(cx, |this, cx| this.stepped(number, answer, cx))
                .ok();
        })
        .detach();
    }

    fn stepped(&mut self, number: u64, answer: Option<CallStepped>, cx: &mut Context<Self>) {
        let goes_on = self.number == number;
        let Some(current) = self.current.as_mut().filter(|_| goes_on) else {
            if let Some(now) = answer.and_then(|answer| answer.call)
                && !matches!(now.state, CallState::Ended | CallState::Elsewhere)
            {
                self.end(now.call, cx);
            }
            return;
        };
        current.asking = false;
        let stepped = answer.unwrap_or_else(|| CallStepped {
            call: None,
            refused: vec![did_not_work()],
        });
        if stepped.refused.iter().any(|refusal| !refusal.warns) {
            self.over(Some(Trouble::Refused(stepped.refused)), cx);
        } else {
            self.stands(stepped.call, cx);
            // Meta's answer can have come before the call had a name to ask for it.
            self.ask_how_it_stands(cx);
            self.ask_next(cx);
        }
    }

    /// Takes how the call stands now, and does with the sound what belongs to it.
    fn stands(&mut self, now: Option<CallNow>, cx: &mut Context<Self>) {
        let Some(current) = &mut self.current else {
            return;
        };
        let takes = matches!(current.wish, Wish::Take(_));
        match now.as_ref().map(|now| now.state) {
            None | Some(CallState::Ended) => return self.over(None, cx),
            Some(CallState::Elsewhere) => return self.over(Some(Trouble::Elsewhere), cx),
            // It was given back, and rings again for everybody.
            Some(CallState::Ringing) if takes => return self.over(None, cx),
            Some(CallState::Talking { .. }) => current.sound.speak(),
            Some(CallState::Taken | CallState::Ringing) => {
                let before = current.now.as_ref().map(|now| now.state);
                // What was asked earlier can be answered later.
                if matches!(before, Some(CallState::Talking { .. })) {
                    return;
                }
            }
        }
        let theirs = now.as_ref().and_then(|now| now.sound.clone());
        if let Some(theirs) = theirs.filter(|_| !current.met) {
            current.met = true;
            match takes {
                true => current.sound.take(theirs),
                false => current.sound.answered(theirs),
            }
        }
        current.now = now;
        cx.notify();
    }

    /// Asks how the call stands, after something about calls has changed.
    fn ask_how_it_stands(&mut self, cx: &mut Context<Self>) {
        let Some(now) = self.now() else {
            return;
        };
        let (number, call) = (self.number, now.call.clone());
        let asked = self.store.read(cx);
        let Some(asked) = asked.whatsapp_ask::<WhatsAppCallNow>(CallOf { call }, cx) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            // A call goes on without the server as long as its sound does.
            if let Ok(now) = asked.await {
                this.update(cx, |this, cx| {
                    if this.number == number {
                        this.stands(now, cx);
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    /// The call is over here, and nobody is heard any more.
    fn over(&mut self, trouble: Option<Trouble>, cx: &mut Context<Self>) {
        self.current = None;
        self.trouble = trouble;
        self.follow_ringing(cx);
        cx.notify();
    }

    /// Ends the call from here, so that Meta and the team hear of it.
    fn end_here(&mut self, trouble: Option<Trouble>, cx: &mut Context<Self>) {
        let call = self.now().map(|now| now.call.clone());
        self.over(trouble, cx);
        if let Some(call) = call {
            self.end(call, cx);
        }
    }

    /// Ends the call from here, unless the server says first that the other person hung up.
    fn end_soon(&mut self, trouble: Option<Trouble>, cx: &mut Context<Self>) {
        let number = self.number;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(GOODBYE).await;
            this.update(cx, |this, cx| {
                if this.current.is_some() && this.number == number {
                    this.end_here(trouble, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn end(&self, call: String, cx: &App) {
        let step = CallStep::End { call };
        let asked = self.store.read(cx);
        if let Some(asked) = asked.whatsapp_ask::<WhatsAppCallStep>(step, cx) {
            asked.detach();
        }
    }

    /// Rings as long as a call waits for somebody, and not while this person is on one.
    fn follow_ringing(&mut self, cx: &mut Context<Self>) {
        let store = self.store.read(cx);
        let waiting = store.whatsapp().map(|standing| &standing.ringing);
        let waiting: Vec<&String> = waiting
            .into_iter()
            .flatten()
            .map(|ring| &ring.call)
            .collect();
        self.quiet.retain(|call| waiting.contains(&call));
        let rings = waiting.iter().any(|call| !self.quiet.contains(*call));
        if !rings || self.current.is_some() {
            self.ringing = None;
        } else if self.ringing.is_none() {
            let stop = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(LONGEST_RING).await;
                this.update(cx, |this: &mut Self, cx| {
                    let store = this.store.read(cx);
                    let waiting = store.whatsapp().map(|standing| &standing.ringing);
                    let calls = waiting.into_iter().flatten().map(|ring| ring.call.clone());
                    this.quiet.extend(calls);
                    this.follow_ringing(cx);
                })
                .ok();
            });
            self.ringing = Some((Ringing::start(), stop));
        }
    }
}

/// Hands on what the sound of a call tells, as long as it goes on.
async fn listen(this: &WeakEntity<CallSound>, told: &Receiver<Event>, cx: &mut AsyncApp) {
    loop {
        cx.background_executor().timer(LISTEN).await;
        for event in told.try_iter() {
            if this.update(cx, |this, cx| this.heard(event, cx)).is_err() {
                return;
            }
        }
    }
}

struct SharedSound(Entity<CallSound>);

impl Global for SharedSound {}

/// Opens the one every window shares, for the store they share.
pub fn open_shared(cx: &mut App) {
    if let Some(store) = Store::shared(cx) {
        let sound = cx.new(|cx| CallSound::new(store, cx));
        cx.set_global(SharedSound(sound));
    }
}
