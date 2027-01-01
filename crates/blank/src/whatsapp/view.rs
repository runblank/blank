//! The frame of WhatsApp: the title row with its tabs, the place that shows, and what lies
//! over it or stands beside it.

use std::collections::HashMap;
use std::mem::discriminant;
use std::rc::Rc;

use gpui::{App, Context, Entity, FocusHandle, SharedString};

use super::frame::AnyPlace;
use super::{Frame, Kind, Place, Tab, open::view_of};
use crate::store::Store;

/// A place that is open.
pub(super) struct Opened {
    pub(super) place: Place,
    pub(super) view: Rc<dyn AnyPlace>,
}

impl Opened {
    /// The name at the top.
    pub(super) fn title(&self, cx: &App) -> SharedString {
        self.view.title(cx).unwrap_or_else(|| self.place.title())
    }
}

/// WhatsApp in a window.
pub struct WhatsAppView {
    store: Option<Entity<Store>>,
    /// The tab that shows under everything else.
    pub(super) tab: Option<Opened>,
    /// The other tabs opened before. They keep what was looked for and how far it was read.
    resting: HashMap<Tab, Opened>,
    /// The pages over the tab, the one on top last.
    trail: Vec<Opened>,
    pub(super) focus_handle: FocusHandle,
}

impl WhatsAppView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            store: None,
            tab: None,
            resting: HashMap::new(),
            trail: Vec::new(),
            focus_handle: cx.focus_handle(),
        }
    }

    /// Hands the view the workspace's store and forgets what it showed of another one.
    pub fn set_store(&mut self, store: Option<Entity<Store>>, cx: &mut Context<Self>) {
        self.store = store;
        self.tab = None;
        self.resting.clear();
        self.trail.clear();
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
        match place.kind() {
            Kind::Tab(tab) => {
                self.trail.clear();
                self.show_tab(tab, place, cx);
            }
            _ => self.lay_over(place, cx),
        }
        cx.notify();
    }

    /// Shows a tab, with what it kept from the last time.
    fn show_tab(&mut self, tab: Tab, place: Place, cx: &mut Context<Self>) {
        let same = |open: &Opened| discriminant(&open.place) == discriminant(&place);
        let (kept, left) = match self.tab.take() {
            Some(open) if same(&open) => (Some(open), None),
            shown => (self.resting.remove(&tab), shown),
        };
        // The people a campaign did not reach are looked at once and not kept.
        if let Some(left) = left
            && !matches!(left.place, Place::Missed { .. })
            && let Kind::Tab(old) = left.place.kind()
        {
            self.resting.insert(old, left);
        }
        self.tab = Some(match kept {
            Some(open) if same(&open) => {
                open.view.go(&place, cx);
                Opened { place, ..open }
            }
            kept => {
                if let Some(kept) = kept {
                    self.resting.insert(tab, kept);
                }
                self.opened(place, cx)
            }
        });
    }
}

impl WhatsAppView {
    /// Lays a page over what shows.
    fn lay_over(&mut self, place: Place, cx: &mut Context<Self>) {
        if self.trail.last().is_none_or(|top| top.place != place) {
            let page = self.opened(place, cx);
            self.trail.push(page);
        }
    }

    /// Goes back from a page to what it lies over.
    pub(super) fn back(&mut self, cx: &mut Context<Self>) {
        self.trail.pop();
        if self.trail.is_empty() && self.tab.is_none() {
            self.open(Tab::Chats.place(), cx);
        }
        cx.notify();
    }

    /// What the WhatsApp view draws.
    pub(super) fn in_window(&self) -> Option<&Opened> {
        self.trail.last().or(self.tab.as_ref())
    }
}
