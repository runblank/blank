//! What a place of WhatsApp tells the frame around it, and what the frame does for a place.

use gpui::{AnyElement, AnyView, App, Context, Entity, Render, SharedString, WeakEntity, Window};

use super::{Place, WhatsAppView};
use crate::store::Store;

/// A place of WhatsApp as its frame sees it. Every method has an answer that suits a place
/// with nothing of its own to say.
pub trait PlaceView: Render + Sized {
    /// The name at the top, when it has to be read first. `None` shows [`Place::title`].
    fn title(&self, _cx: &App) -> Option<SharedString> {
        None
    }

    /// The buttons at the right end of the title row, from left to right.
    fn buttons(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> Vec<AnyElement> {
        Vec::new()
    }

    /// Takes another place of the same kind, such as another chat or another part of a tab.
    fn go(&mut self, _place: &Place, _cx: &mut Context<Self>) {}
}

/// Any place's view, so that the frame can hold one of each.
pub(super) trait AnyPlace {
    fn view(&self) -> AnyView;
    fn title(&self, cx: &App) -> Option<SharedString>;
    fn buttons(&self, window: &mut Window, cx: &mut App) -> Vec<AnyElement>;
    fn go(&self, place: &Place, cx: &mut App);
}

impl<V: PlaceView> AnyPlace for Entity<V> {
    fn view(&self) -> AnyView {
        self.clone().into()
    }

    fn title(&self, cx: &App) -> Option<SharedString> {
        self.read(cx).title(cx)
    }

    fn buttons(&self, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
        self.update(cx, |view, cx| view.buttons(window, cx))
    }

    fn go(&self, place: &Place, cx: &mut App) {
        self.update(cx, |view, cx| view.go(place, cx));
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

    /// Goes back from a page to what it lies over.
    pub fn back(&self, cx: &mut App) {
        self.after(cx, WhatsAppView::back);
    }

    /// Closes the side panel.
    pub fn close_side(&self, cx: &mut App) {
        self.after(cx, WhatsAppView::close_side);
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
