//! The frame of WhatsApp: the title row with its tabs, and the place that shows.

use std::rc::Rc;

use gpui::{Context, Entity, FocusHandle};

use super::frame::AnyPlace;
use super::{Frame, Place, open::view_of};
use crate::store::Store;

/// A place that is open.
pub(super) struct Opened {
    pub(super) place: Place,
    pub(super) view: Rc<dyn AnyPlace>,
}

/// WhatsApp in a window.
pub struct WhatsAppView {
    store: Option<Entity<Store>>,
    /// The tab that shows under everything else.
    pub(super) tab: Option<Opened>,
    pub(super) focus_handle: FocusHandle,
}

impl WhatsAppView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            store: None,
            tab: None,
            focus_handle: cx.focus_handle(),
        }
    }

    /// Hands the view the workspace's store and forgets what it showed of another one.
    pub fn set_store(&mut self, store: Option<Entity<Store>>, cx: &mut Context<Self>) {
        self.store = store;
        self.tab = None;
        cx.notify();
    }

    fn make(&self, place: &Place, cx: &mut Context<Self>) -> Rc<dyn AnyPlace> {
        view_of(
            place,
            Frame::new(cx.weak_entity(), self.store.clone()),
            &mut *cx,
        )
    }

    fn opened(&self, place: Place, cx: &mut Context<Self>) -> Opened {
        Opened {
            view: self.make(&place, cx),
            place,
        }
    }

    /// Opens a place as its kind asks for.
    pub fn open(&mut self, place: Place, cx: &mut Context<Self>) {
        self.tab = Some(self.opened(place, cx));
        cx.notify();
    }
}
