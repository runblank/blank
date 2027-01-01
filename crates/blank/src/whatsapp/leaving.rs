//! Places that were closed while something that was sent from them has no answer yet. They go
//! on until it is there, so that nothing stops half way. What was refused then is told in the
//! window, and stands in the place again when somebody comes back to it.

use std::{cell::Cell, rc::Rc, time::Duration};

use blank_protocol::whatsapp::{Part, WhatsAppNews};
use gpui::{App, AsyncApp, Entity, EntityId, Global, Subscription};

use super::{Place, frame::AnyPlace};
use crate::store::{Store, StoreEvent};

/// How many closed places with something refused in them are kept.
const MOST_REFUSED: usize = 20;

/// How long after the draft of a closed form couldn't be kept it is tried again, and how many
/// times while the workspace can be reached.
const TRY_AGAIN: Duration = Duration::from_secs(5);
const MOST_TRIES: usize = 20;

/// One place that was closed.
struct Left {
    place: Place,
    /// The workspace it is about, as [`Store::world`] counts them.
    world: u64,
    /// The window it was in, while that is open.
    window: Option<EntityId>,
    view: Rc<dyn AnyPlace>,
    /// Keeps the place from opening or closing something else in the window.
    gone: Rc<Cell<bool>>,
    /// It has its answer, and stays only for what was written in it.
    answered: bool,
    _answer: Subscription,
}

/// The places that were closed, the newest last.
#[derive(Default)]
struct Leaving(Vec<Left>);

impl Global for Leaving {}

/// Lets a place that was closed go on, when something was sent from it.
pub(super) fn leave(
    (place, view): (Place, Rc<dyn AnyPlace>),
    window: Option<EntityId>,
    store: &Entity<Store>,
    cx: &mut App,
) {
    let Some(gone) = view.waits(cx) else {
        return;
    };
    gone.set(true);
    let world = store.read(cx).world();
    let store = store.clone();
    let answer = view.watch(Box::new(move |cx| look(&store, cx)), cx);
    cx.default_global::<Leaving>().0.push(Left {
        place,
        world,
        window,
        view,
        gone,
        answered: false,
        _answer: answer,
    });
}

/// Looks which of them have their answer by now, and tells what was refused.
pub(super) fn look(store: &Entity<Store>, cx: &mut App) {
    let mut told = Vec::new();
    for mut left in std::mem::take(&mut cx.default_global::<Leaving>().0) {
        if !left.answered && left.view.waits(cx).is_none() {
            left.answered = true;
            let refused = refused_in(&left.place, &*left.view, cx);
            let stays = refused.is_some() && left.window.is_some() && left.view.has_words(cx);
            told.extend(refused);
            if !stays {
                continue;
            }
        }
        cx.global_mut::<Leaving>().0.push(left);
    }
    let all = &mut cx.global_mut::<Leaving>().0;
    while all.iter().filter(|left| left.answered).count() > MOST_REFUSED {
        let first = all.iter().position(|left| left.answered);
        all.remove(first.unwrap_or_default());
    }
    for words in told {
        store.update(cx, |_, cx| cx.emit(StoreEvent::NotDone(words)));
    }
}

/// What the window says of a place where nobody reads what was refused.
pub(super) fn refused_in(place: &Place, view: &dyn AnyPlace, cx: &App) -> Option<String> {
    let why = view.refused(cx)?;
    let what = view.called(cx).unwrap_or_else(|| place.title());
    Some(about(&what, &why))
}

/// What the window says when something didn't work that nobody looks at any more.
pub(super) fn about(what: &str, why: &str) -> String {
    match what {
        "" => why.to_string(),
        what => format!("{what}: {why}"),
    }
}

/// A place that somebody comes back to, with what was written in it and refused after it was
/// closed.
pub(super) fn come_back(place: &Place, window: EntityId, cx: &mut App) -> Option<Rc<dyn AnyPlace>> {
    let all = &mut cx.default_global::<Leaving>().0;
    let same = |left: &Left| left.place == *place && left.window == Some(window);
    let at = all.iter().position(|left| left.answered && same(left))?;
    let left = all.remove(at);
    left.gone.set(false);
    // Much may have changed since it was closed.
    let parts = Part::ALL.to_vec();
    left.view.heard(&WhatsAppNews { parts, chat: None }, cx);
    Some(left.view)
}

/// Forgets the places that are about another workspace than the one that is open now.
pub(super) fn forget_others(store: &Entity<Store>, cx: &mut App) {
    let world = store.read(cx).world();
    if cx.has_global::<Leaving>() {
        let all = &mut cx.global_mut::<Leaving>().0;
        all.retain(|left| left.world == world);
    }
}

/// Keeps the draft of a form that was opened in `world` and is closed now. `keep` says whether
/// that is settled. Otherwise it is tried again once the workspace can be reached, and never in
/// another one.
pub(super) async fn keep_trying(
    (store, world): (&Entity<Store>, Option<u64>),
    cx: &mut AsyncApp,
    mut keep: impl AsyncFnMut(&mut AsyncApp) -> bool,
) {
    let mut tries = 0;
    while tries < MOST_TRIES {
        let (now, open) =
            store.read_with(cx, |store, _| (store.world(), store.open_link().is_some()));
        if Some(now) != world || open && keep(cx).await {
            return;
        }
        tries += usize::from(open);
        cx.background_executor().timer(TRY_AGAIN).await;
    }
    tracing::warn!("the draft of a closed form was given up");
}
