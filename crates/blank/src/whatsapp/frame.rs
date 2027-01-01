//! What a place of WhatsApp tells the frame around it, and what the frame does for a place.

use gpui::{AnyView, App, Context, Entity, Render, WeakEntity};

use super::{Place, WhatsAppView};
use crate::store::Store;

/// A place of WhatsApp as its frame sees it. Every method has an answer that suits a place
/// with nothing of its own to say.
pub trait PlaceView: Render + Sized {}

/// Any place's view, so that the frame can hold one of each.
pub(super) trait AnyPlace {
    fn view(&self) -> AnyView;
}

impl<V: PlaceView> AnyPlace for Entity<V> {
    fn view(&self) -> AnyView {
        self.clone().into()
    }
}

/// What a place holds of the frame around it: the store, and the way to other places. What
/// it asks for happens right after the place has finished its own work.
#[derive(Clone)]
pub struct Frame {
    view: WeakEntity<WhatsAppView>,
    store: Option<Entity<Store>>,
}

impl Frame {
    pub(super) fn new(view: WeakEntity<WhatsAppView>, store: Option<Entity<Store>>) -> Self {
        Self { view, store }
    }

    /// The workspace's store, when the window has one.
    pub fn store(&self) -> Option<&Entity<Store>> {
        self.store.as_ref()
    }

    /// Opens a place. A tab takes the place of what shows, a page lies over it, a side panel
    /// stands beside its tab or page, and a dialog lies over the window.
    pub fn open(&self, place: Place, cx: &mut App) {
        self.after(cx, |view, cx| view.open(place, cx));
    }

    fn after(
        &self,
        cx: &mut App,
        act: impl FnOnce(&mut WhatsAppView, &mut Context<WhatsAppView>) + 'static,
    ) {
        let view = self.view.clone();
        cx.defer(move |cx| {
            view.update(cx, act).ok();
        });
    }
}
