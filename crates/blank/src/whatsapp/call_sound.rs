//! The sound of a call that rings. Every window shares it.

use std::{collections::HashSet, time::Duration};

use blank_call::Ringing;
use blank_protocol::{call::WhatsAppCallStep, whatsapp::CallStep};
use gpui::{App, AppContext, Context, Entity, Global, Subscription, Task};

use crate::store::Store;

/// Nobody lets it ring longer. It only takes so long when the server is gone.
const LONGEST_RING: Duration = Duration::from_secs(120);

/// The sound of the calls that ring.
pub struct CallSound {
    store: Entity<Store>,
    /// The calls that no longer ring here, because the person has done something about them.
    quiet: HashSet<String>,
    ringing: Option<(Ringing, Task<()>)>,
    _store: Subscription,
}

impl CallSound {
    fn new(store: Entity<Store>, cx: &mut Context<Self>) -> Self {
        let standing = cx.observe(&store, |this, _, cx| this.follow_ringing(cx));
        Self {
            store,
            quiet: HashSet::new(),
            ringing: None,
            _store: standing,
        }
    }

    /// The one every window shares, once `open_shared` has run.
    pub fn shared(cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<SharedSound>()
            .map(|shared| shared.0.clone())
    }

    /// Declines a call that rings.
    pub fn decline(&mut self, call: String, cx: &mut Context<Self>) {
        self.quiet.insert(call.clone());
        self.follow_ringing(cx);
        self.end(call, cx);
    }

    fn end(&self, call: String, cx: &App) {
        let step = CallStep::End { call };
        let asked = self.store.read(cx);
        if let Some(asked) = asked.whatsapp_ask::<WhatsAppCallStep>(step, cx) {
            asked.detach();
        }
    }

    /// Rings as long as a call waits for somebody.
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
        if !rings {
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

struct SharedSound(Entity<CallSound>);

impl Global for SharedSound {}

/// Opens the one every window shares, for the store they share.
pub fn open_shared(cx: &mut App) {
    if let Some(store) = Store::shared(cx) {
        let sound = cx.new(|cx| CallSound::new(store, cx));
        cx.set_global(SharedSound(sound));
    }
}
