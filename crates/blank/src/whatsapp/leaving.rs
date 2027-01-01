//! Places that were closed while something that was sent from them has no answer yet. They go
//! on until it is there, so that nothing stops half way. What was refused then is told in the
//! window.

use std::rc::Rc;

use gpui::{App, Entity, Global, Subscription};

use super::{Place, frame::AnyPlace};
use crate::store::{Store, StoreEvent};

/// One place that was closed.
struct Left {
    place: Place,
    /// The workspace it is about, as [`Store::world`] counts them.
    world: u64,
    view: Rc<dyn AnyPlace>,
    _answer: Subscription,
}

/// The places that were closed, the newest last.
#[derive(Default)]
struct Leaving(Vec<Left>);

impl Global for Leaving {}

/// Lets a place that was closed go on, when something was sent from it.
pub(super) fn leave((place, view): (Place, Rc<dyn AnyPlace>), store: &Entity<Store>, cx: &mut App) {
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
        view,
        _answer: answer,
    });
}

/// Looks which of them have their answer by now, and tells what was refused.
pub(super) fn look(store: &Entity<Store>, cx: &mut App) {
    let mut told = Vec::new();
    for left in std::mem::take(&mut cx.default_global::<Leaving>().0) {
        if left.view.waits(cx).is_some() {
            cx.global_mut::<Leaving>().0.push(left);
            continue;
        }
        let refused = left.view.refused(cx);
        told.extend(refused.map(|why| about(&left.place.title(), &why)));
    }
    for words in told {
        store.update(cx, |_, cx| cx.emit(StoreEvent::NotDone(words)));
    }
}

/// What the window says when something didn't work that nobody looks at any more.
pub(super) fn about(what: &str, why: &str) -> String {
    match what {
        "" => why.to_string(),
        what => format!("{what}: {why}"),
    }
}

/// Forgets the places that are about another workspace than the one that is open now.
pub(super) fn forget_others(store: &Entity<Store>, cx: &mut App) {
    let world = store.read(cx).world();
    if cx.has_global::<Leaving>() {
        let all = &mut cx.global_mut::<Leaving>().0;
        all.retain(|left| left.world == world);
    }
}
