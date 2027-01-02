//! The frame of WhatsApp: the title row with its tabs, the place that shows, and what lies
//! over it or stands beside it.

use std::collections::{HashMap, HashSet};
use std::mem::{self, discriminant};
use std::rc::Rc;

use blank_core::{Json, SheetRef};
use blank_protocol::whatsapp::{Part, Standing, WhatsAppNews};
use gpui::{
    AnyView, App, Context, Entity, EntityId, EventEmitter, FocusHandle, SharedString, Subscription,
    Window,
};

use super::frame::AnyPlace;
use super::{Frame, Kind, Place, PlaceView, Tab, leaving, open::view_of, tab_strip::TabStrip};
use crate::store::{Store, StoreEvent};

/// What WhatsApp asks of the window around it.
#[derive(Clone, PartialEq, Eq)]
pub enum WhatsAppEvent {
    /// Another place is to be shown, as [`WhatsAppView::shown_in`] says.
    Opened,
    /// This sheet is to be shown in place of WhatsApp.
    OpenSheet(SheetRef),
    /// The owner's list with this id is to be shown in place of WhatsApp, with the row of
    /// this key marked.
    List { list: String, row: Option<Json> },
    /// The page in Settings has grown at its end, and that is to be seen.
    Grew,
}

/// Where the window shows the place that is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShownIn {
    /// In the WhatsApp view.
    Window,
    /// In the WhatsApp part of Settings.
    Settings,
    /// In the WhatsApp view, over Settings, where the way back leads.
    OverSettings,
}

/// A place that is open, and the side panel beside it.
pub(super) struct Opened {
    pub(super) place: Place,
    pub(super) view: Rc<dyn AnyPlace>,
    pub(super) side: Option<(Place, Rc<dyn AnyPlace>)>,
}

impl Opened {
    /// The name at the top.
    pub(super) fn title(&self, cx: &App) -> SharedString {
        self.view.title(cx).unwrap_or_else(|| self.place.title())
    }

    /// Puts another side panel beside the place, or none, and lets the place know.
    fn stand(&mut self, side: Option<(Place, Rc<dyn AnyPlace>)>, cx: &mut App) {
        self.side = side;
        let side = self.side.as_ref().map(|(place, _)| place);
        self.view.beside(side, cx);
    }
}

/// Follows a place that is open.
struct Followed {
    /// Something that was sent from it had no answer yet when it changed last.
    waited: bool,
    _changed: Subscription,
}

/// Where a place stands that asks for something.
#[derive(Clone, Copy)]
enum Stands {
    /// Somebody looks at it.
    InFront,
    /// Somebody went elsewhere, with this many pages over it.
    Under(usize),
}

/// WhatsApp in a window.
pub struct WhatsAppView {
    store: Option<Entity<Store>>,
    /// Hears when something in WhatsApp changed, and how it stands.
    _heard: Vec<Subscription>,
    /// How WhatsApp stands, as the title row shows it.
    pub(super) standing: Option<Standing>,
    /// The tab that shows under everything else.
    pub(super) tab: Option<Opened>,
    /// The other tabs opened before. They keep what was looked for and how far it was read.
    resting: HashMap<Tab, Opened>,
    /// The pages over the tab and those in Settings, the one on top last.
    trail: Vec<Opened>,
    /// The dialog over the window.
    dialog: Option<(Place, Rc<dyn AnyPlace>)>,
    /// Everything that was open when something was opened or closed last.
    were_open: Vec<(Place, Rc<dyn AnyPlace>)>,
    /// The same places by their views.
    followed: HashMap<EntityId, Followed>,
    _closed: [Subscription; 2],
    pub(super) focus_handle: FocusHandle,
    /// Whether what was opened last still has to take the keyboard.
    keyboard_due: bool,
    /// Whether the window shows WhatsApp, in its view or in Settings.
    in_sight: bool,
    /// Something changes that nobody looks at, so the window stays where it is.
    out_of_sight: bool,
    /// The room of the tabs in the title row.
    pub(super) strip: TabStrip,
    /// The place that asked for something just now, and where it stood.
    asked: Option<(EntityId, Stands)>,
}

impl EventEmitter<WhatsAppEvent> for WhatsAppView {}

impl WhatsAppView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let (this, here) = (cx.weak_entity(), cx.entity());
        let changed = App::observe(cx, &here, move |_, cx| {
            this.update(cx, Self::let_go_on).ok();
        });
        let closed = cx.on_release(|this, cx| {
            if let Some(store) = &this.store {
                for open in this.all_open() {
                    leaving::leave(open, None, store, cx);
                }
            }
        });
        Self {
            store: None,
            _heard: Vec::new(),
            standing: None,
            tab: None,
            resting: HashMap::new(),
            trail: Vec::new(),
            dialog: None,
            were_open: Vec::new(),
            followed: HashMap::new(),
            _closed: [changed, closed],
            focus_handle: cx.focus_handle(),
            keyboard_due: false,
            in_sight: false,
            out_of_sight: false,
            strip: TabStrip::default(),
            asked: None,
        }
    }

    /// Hands the view the workspace's store and forgets what it showed of another one.
    pub fn set_store(&mut self, store: Option<Entity<Store>>, cx: &mut Context<Self>) {
        self._heard = store
            .iter()
            .flat_map(|store| Self::hear(store, cx))
            .collect();
        self.standing = store
            .as_ref()
            .and_then(|store| store.read(cx).whatsapp().cloned());
        self.store = store;
        self.tab = None;
        self.resting.clear();
        self.trail.clear();
        self.dialog = None;
        self.were_open.clear();
        self.followed.clear();
        if let Some(store) = &self.store {
            leaving::forget_others(store, cx);
        }
        cx.notify();
    }

    /// Everything that is open, also what lies under something else.
    fn all_open(&self) -> Vec<(Place, Rc<dyn AnyPlace>)> {
        let mut all = Vec::new();
        for open in self
            .trail
            .iter()
            .chain(&self.tab)
            .chain(self.resting.values())
        {
            all.push((open.place.clone(), open.view.clone()));
            all.extend(open.side.clone());
        }
        all.extend(self.dialog.clone());
        all
    }

    /// Lets the places go on that were closed since the last time and wait for an answer.
    fn let_go_on(&mut self, cx: &mut Context<Self>) {
        let open = self.all_open();
        let id = |view: &Rc<dyn AnyPlace>| view.view().entity_id();
        let here: HashSet<EntityId> = open.iter().map(|(_, view)| id(view)).collect();
        for closed in mem::replace(&mut self.were_open, open) {
            if let Some(store) = self
                .store
                .as_ref()
                .filter(|_| !here.contains(&id(&closed.1)))
            {
                leaving::leave(closed, Some(cx.entity_id()), store, cx);
            }
        }
        self.followed.retain(|view, _| here.contains(view));
        for (_, view) in self.were_open.clone() {
            self.follow(&*view, cx);
        }
    }

    /// Follows a place as long as it is open.
    fn follow(&mut self, view: &dyn AnyPlace, cx: &mut Context<Self>) {
        let (this, id) = (cx.weak_entity(), view.view().entity_id());
        if self.followed.contains_key(&id) {
            return;
        }
        let changed = move |cx: &mut App| {
            this.update(cx, |this, cx| this.say_unseen(id, cx)).ok();
        };
        let followed = Followed {
            waited: view.waits(cx).is_some(),
            _changed: view.watch(Box::new(changed), cx),
        };
        self.followed.insert(id, followed);
    }

    /// Lets the window say what was refused in a place while somebody looks at something else.
    /// Whoever looks at the place reads it there.
    fn say_unseen(&mut self, id: EntityId, cx: &mut Context<Self>) {
        let mut open = self.were_open.iter();
        let open = open.find(|(_, view)| view.view().entity_id() == id);
        let Some(((place, view), followed)) = open.zip(self.followed.get_mut(&id)) else {
            return;
        };
        let waits = view.waits(cx).is_some();
        let answered = mem::replace(&mut followed.waited, waits) && !waits;
        let seen = matches!(self.stands(id), Some(Stands::InFront));
        let refused = leaving::refused_in(place, &**view, cx).filter(|_| answered && !seen);
        if let Some((words, store)) = refused.zip(self.store.clone()) {
            store.update(cx, |_, cx| cx.emit(StoreEvent::NotDone(words)));
        }
    }

    /// The workspace's store, when the window has one.
    pub(super) fn store(&self) -> Option<&Entity<Store>> {
        self.store.as_ref()
    }

    /// Hears from the store what changed in WhatsApp.
    fn hear(store: &Entity<Store>, cx: &mut Context<Self>) -> [Subscription; 2] {
        [
            cx.subscribe(store, |this, _, event: &StoreEvent, cx| {
                if let StoreEvent::WhatsApp(news) = event {
                    this.heard(news, cx);
                }
            }),
            cx.observe(store, |this, store, cx| {
                let standing = store.read(cx).whatsapp();
                if this.standing.as_ref() != standing {
                    this.standing = standing.cloned();
                    this.meet_standing(cx);
                    cx.notify();
                }
            }),
        ]
    }

    /// Tells every open place what changed, so that it reads that again.
    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        let open = self.trail.iter().chain(&self.tab);
        for open in open.chain(self.resting.values()) {
            open.view.heard(news, cx);
            if let Some((_, side)) = &open.side {
                side.heard(news, cx);
            }
        }
        if let Some((_, dialog)) = &self.dialog {
            dialog.heard(news, cx);
        }
    }

    /// Whether no number is connected, which leaves only connecting one.
    fn has_no_number(&self) -> bool {
        self.standing
            .as_ref()
            .is_some_and(|standing| standing.numbers.is_empty())
    }

    /// Whether the server said that a number is connected.
    fn has_number(&self) -> bool {
        self.standing.is_some() && !self.has_no_number()
    }

    /// Shows how to connect a number in place of the tabs when there is none.
    fn meet_standing(&mut self, cx: &mut Context<Self>) {
        if self.has_no_number() && self.tab.is_some() {
            self.tab = None;
            self.resting.clear();
            if self.trail.is_empty() {
                self.open(Place::Connect { again: None }, cx);
            }
        }
    }

    fn make(&self, place: &Place, cx: &mut Context<Self>) -> Rc<dyn AnyPlace> {
        if let Some(view) = leaving::come_back(place, cx.entity_id(), cx) {
            return view;
        }
        let frame = Frame::new(cx.weak_entity(), self.store.clone()).opened_now(cx);
        let view = view_of(place, frame.clone(), &mut *cx);
        frame.is_of(view.view().entity_id());
        view
    }

    fn opened(&self, place: Place, cx: &mut Context<Self>) -> Opened {
        Opened {
            view: self.make(&place, cx),
            place,
            side: None,
        }
    }

    /// Shows WhatsApp as it was left, on its chats the first time.
    pub fn show(&mut self, cx: &mut Context<Self>) {
        self.leave_settings(cx);
        // A number may have been connected somewhere else since the person left.
        let connecting = |open: &Opened| matches!(open.place, Place::Connect { again: None });
        if self.tab.is_none() && self.has_number() && self.trail.iter().all(connecting) {
            self.trail.clear();
        }
        if self.tab.is_none() && self.trail.is_empty() {
            self.open(Tab::Chats.place(), cx);
            return;
        }
        self.keyboard_due = true;
        self.tell(WhatsAppEvent::Opened, cx);
        cx.notify();
    }

    /// Opens a place as its kind asks for.
    pub fn open(&mut self, place: Place, cx: &mut Context<Self>) {
        let place = match place.kind() {
            Kind::Tab(_) if self.has_no_number() => Place::Connect { again: None },
            _ => place,
        };
        match place.kind() {
            Kind::Tab(tab) => {
                self.trail.clear();
                self.dialog = None;
                self.show_tab(tab, place, cx);
            }
            Kind::Page | Kind::Settings => {
                self.dialog = None;
                self.lay_over(place, cx);
            }
            Kind::Side => {
                if let Some(beside) = place.beside() {
                    self.stand_beside(beside, cx);
                }
                let under = self.trail.last_mut().or(self.tab.as_mut());
                let old = under.and_then(|under| under.side.take());
                let same = old.filter(|(old, view)| {
                    discriminant(old) == discriminant(&place)
                        && view.waits(cx).is_none()
                        && view.turn(&place, cx)
                });
                let view = same.map_or_else(|| self.make(&place, cx), |(_, view)| view);
                if let Some(under) = self.trail.last_mut().or(self.tab.as_mut()) {
                    under.stand(Some((place, view)), cx);
                }
                self.dialog = None;
            }
            // It lies over whatever the window shows, such as a record with a chat on it.
            Kind::Dialog => {
                let view = self.make(&place, cx);
                self.dialog = Some((place, view));
                self.keyboard_due = true;
                cx.notify();
                return;
            }
        }
        self.keyboard_due = true;
        self.tell(WhatsAppEvent::Opened, cx);
        cx.notify();
    }

    /// Opens a dialog whose view is made already.
    pub(super) fn open_dialog<V: PlaceView>(
        &mut self,
        place: Place,
        dialog: Entity<V>,
        cx: &mut Context<Self>,
    ) {
        let before = leaving::come_back(&place, cx.entity_id(), cx);
        let dialog = before.unwrap_or_else(|| Rc::new(dialog));
        self.dialog = Some((place, dialog));
        self.keyboard_due = true;
        cx.notify();
    }

    /// Brings the tab or page a side panel belongs to on top, when it isn't there yet.
    fn stand_beside(&mut self, beside: Place, cx: &mut Context<Self>) {
        let under = self.trail.last_mut().or(self.tab.as_mut());
        match under {
            Some(under) if under.place == beside => {}
            // The panel of a campaign stands beside each of its tabs.
            Some(Opened {
                place: Place::CampaignsIn(_),
                ..
            }) if beside == Place::Campaigns => {}
            Some(under) if under.place.shares_view(&beside) => {
                under.view.go(&beside, cx);
                under.place = beside;
            }
            _ => self.open(beside, cx),
        }
    }

    /// Shows a tab, with what it kept from the last time.
    fn show_tab(&mut self, tab: Tab, place: Place, cx: &mut Context<Self>) {
        let same = |open: &Opened| open.place.shares_view(&place);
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
            Some(mut open) if same(&open) => {
                open.view.go(&place, cx);
                open.place = place;
                open.stand(None, cx);
                open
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
    /// Whether the window shows WhatsApp now.
    pub fn set_in_sight(&mut self, in_sight: bool) {
        self.in_sight = in_sight;
    }

    /// Lets the window know, unless nobody looks at what changes.
    pub(super) fn tell(&self, event: WhatsAppEvent, cx: &mut Context<Self>) {
        if !self.out_of_sight {
            cx.emit(event);
        }
    }

    /// Where the place with this view stands. `None` when it was closed or its tab rests.
    fn stands(&self, of: EntityId) -> Option<Stands> {
        let is = |view: &Rc<dyn AnyPlace>| view.view().entity_id() == of;
        if self.dialog.as_ref().is_some_and(|(_, dialog)| is(dialog)) {
            return Some(Stands::InFront);
        }
        let mut open = self.trail.iter().rev().chain(&self.tab);
        let over = open.position(|open| {
            let side = open.side.as_ref();
            is(&open.view) || side.is_some_and(|(_, side)| is(side))
        });
        match over {
            Some(0) if self.in_sight => Some(Stands::InFront),
            Some(over) => Some(Stands::Under(over)),
            // What it asked for right before may have closed it.
            None => self.asked.filter(|(asked, _)| *asked == of).map(|it| it.1),
        }
    }

    /// Does what the place with the view `of` asks for. When somebody went elsewhere since,
    /// it happens under what they look at now, and the window stays there.
    pub(super) fn act(
        &mut self,
        of: Option<EntityId>,
        act: impl FnOnce(&mut Self, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) {
        let Some(of) = of else {
            return act(self, cx);
        };
        let Some(stands) = self.stands(of) else {
            return;
        };
        self.asked = Some((of, stands));
        let here = cx.weak_entity();
        cx.defer(move |cx| {
            here.update(cx, |this, _| this.asked = None).ok();
        });
        let Stands::Under(over) = stands else {
            return act(self, cx);
        };
        let under = self.trail.len().saturating_sub(over);
        let over = self.trail.split_off(under);
        let (dialog, keyboard_due) = (self.dialog.clone(), self.keyboard_due);
        self.out_of_sight = true;
        act(self, cx);
        self.out_of_sight = false;
        self.trail.extend(over);
        self.dialog = dialog;
        self.keyboard_due = keyboard_due;
    }

    /// Lays a page over what shows. A page of Settings lies over the list of numbers, where
    /// its way back leads.
    fn lay_over(&mut self, place: Place, cx: &mut Context<Self>) {
        if place == Place::Numbers {
            self.leave_settings(cx);
        } else if place.kind() == Kind::Settings && !self.has_settings() {
            let numbers = self.opened(Place::Numbers, cx);
            self.trail.push(numbers);
        }
        if self.trail.last().is_none_or(|top| top.place != place) {
            let page = self.opened(place, cx);
            self.trail.push(page);
        }
    }

    /// Goes back from a page to what it lies over.
    pub(super) fn back(&mut self, cx: &mut Context<Self>) {
        self.trail.pop();
        self.dialog = None;
        // What the panel beside is about may have another name by now, or be gone.
        let under = self.trail.last().or(self.tab.as_ref());
        if let Some((_, side)) = under.and_then(|under| under.side.as_ref()) {
            let parts = Part::ALL.to_vec();
            side.heard(&WhatsAppNews { parts, chat: None }, cx);
        }
        if self.trail.is_empty() && self.tab.is_none() {
            self.open(Tab::Chats.place(), cx);
        }
        self.keyboard_due = true;
        self.tell(WhatsAppEvent::Opened, cx);
        cx.notify();
    }

    /// Leaves WhatsApp for one of the owner's lists.
    pub(super) fn open_list(&mut self, list: String, row: Option<Json>, cx: &mut Context<Self>) {
        self.dialog = None;
        self.tell(WhatsAppEvent::List { list, row }, cx);
        cx.notify();
    }

    /// Closes the side panel.
    pub(super) fn close_side(&mut self, cx: &mut Context<Self>) {
        if let Some(under) = self.trail.last_mut().or(self.tab.as_mut())
            && under.side.is_some()
        {
            under.stand(None, cx);
            cx.notify();
        }
    }

    /// Closes the dialog.
    pub(super) fn close_dialog(&mut self, cx: &mut Context<Self>) {
        if self.dialog.take().is_some() {
            self.keyboard_due = true;
            cx.notify();
        }
    }

    /// The dialog that is open. It lies over the window, so the window draws it.
    pub fn dialog(&self) -> Option<AnyView> {
        self.dialog.as_ref().map(|(_, dialog)| dialog.view())
    }

    /// Whether the dialog that is open leaves the bar in use.
    pub fn dialog_keeps_bar(&self, cx: &App) -> bool {
        self.dialog
            .as_ref()
            .is_some_and(|(_, dialog)| dialog.keeps_bar(cx))
    }
}

impl WhatsAppView {
    /// Takes away the pages in Settings and those over them, when Settings closes.
    pub fn leave_settings(&mut self, cx: &mut Context<Self>) {
        if let Some(first) = self.trail.iter().position(Opened::is_settings) {
            self.trail.truncate(first);
            self.dialog = None;
            cx.notify();
        }
    }

    fn has_settings(&self) -> bool {
        self.trail.iter().any(Opened::is_settings)
    }

    /// Where the window shows what is open.
    pub fn shown_in(&self) -> ShownIn {
        match self.trail.last() {
            Some(top) if top.is_settings() => ShownIn::Settings,
            Some(_) if self.has_settings() => ShownIn::OverSettings,
            _ => ShownIn::Window,
        }
    }

    /// Whether the sidebar marks Settings and not WhatsApp for what is open.
    pub fn marks_settings(&self) -> bool {
        self.trail.last().is_some_and(|top| match top.place {
            Place::Connect { .. } => self.has_settings(),
            _ => top.place.is_about_settings(),
        })
    }

    /// What the WhatsApp view draws: the page on top, or what lies under Settings.
    pub(super) fn in_window(&self) -> Option<&Opened> {
        let shown = match self.shown_in() {
            ShownIn::Settings => self
                .trail
                .iter()
                .take_while(|open| !open.is_settings())
                .last(),
            _ => self.trail.last(),
        };
        shown.or(self.tab.as_ref())
    }

    /// The id of the chat that is open in the WhatsApp view.
    pub fn open_chat(&self, cx: &App) -> Option<String> {
        self.in_window()?.view.open_chat(cx)
    }

    /// What the WhatsApp part of Settings draws, and whether it lies over the numbers.
    pub(super) fn in_settings(&self) -> Option<(&Opened, bool)> {
        let open = self.trail.iter().rev().find(|open| open.is_settings())?;
        Some((open, open.place != Place::Numbers))
    }
}

impl Opened {
    fn is_settings(&self) -> bool {
        self.place.kind() == Kind::Settings
    }
}

impl WhatsAppView {
    /// Escape: closes the topmost thing. Returns whether there was one, so that the window
    /// leaves WhatsApp only from a tab with nothing open.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        if let Some((_, dialog)) = self.dialog.clone() {
            if !dialog.dismiss(cx) {
                self.close_dialog(cx);
            }
            return true;
        }
        let Some(top) = self.trail.last().or(self.tab.as_ref()) else {
            return false;
        };
        let (view, side) = (top.view.clone(), top.side.clone());
        if let Some((_, side)) = side {
            if !side.dismiss(cx) && !view.dismiss(cx) {
                self.close_side(cx);
            }
            return true;
        }
        if view.dismiss(cx) {
            return true;
        }
        let goes_back = match self.shown_in() {
            ShownIn::Window => !self.trail.is_empty() && self.tab.is_some(),
            ShownIn::Settings => self.in_settings().is_some_and(|(_, over)| over),
            ShownIn::OverSettings => true,
        };
        if goes_back {
            self.back(cx);
        }
        goes_back
    }
}

impl WhatsAppView {
    /// Gives the keyboard to what was opened last.
    pub fn give_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !mem::take(&mut self.keyboard_due) {
            return;
        }
        let view = match (&self.dialog, self.trail.last().or(self.tab.as_ref())) {
            (Some((_, dialog)), _) => Some(dialog),
            (None, Some(open)) => Some(&open.view),
            (None, None) => None,
        };
        let handle = view
            .and_then(|view| view.keyboard(cx))
            .unwrap_or_else(|| self.focus_handle.clone());
        window.focus(&handle, cx);
    }
}
