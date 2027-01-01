//! What a place of WhatsApp tells the frame around it, and what the frame does for a place.

use std::{cell::Cell, rc::Rc};

use blank_core::{Json, SheetRef};
use blank_protocol::whatsapp::WhatsAppNews;
use blank_ui::Button;
use blank_whatsapp::Refusal;
use gpui::{
    AnyElement, AnyView, App, Context, Entity, EntityId, FocusHandle, Render, SharedString,
    Subscription, WeakEntity, Window,
};

use super::{Place, WhatsAppEvent, WhatsAppView, leaving};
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

    /// Another side panel stands beside the view, or none anymore: marks the row it is of.
    fn beside(&mut self, _side: Option<&Place>, _cx: &mut Context<Self>) {}

    /// Another side panel of the same kind takes the place of this one: a panel that can show
    /// it too takes it, keeps what it shows until that was read, and returns true.
    fn turn(&mut self, _place: &Place, _cx: &mut Context<Self>) -> bool {
        false
    }

    /// Something in WhatsApp changed: reads again what the view shows of it. What a person
    /// was typing stays.
    fn heard(&mut self, _news: &WhatsAppNews, _cx: &mut Context<Self>) {}

    /// Escape: closes the topmost thing the view has open itself, such as a menu. Returns
    /// whether there was one.
    fn dismiss(&mut self, _cx: &mut Context<Self>) -> bool {
        false
    }

    /// Whether the bar under the window stays in use while this dialog is open.
    fn keeps_bar(&self, _cx: &App) -> bool {
        false
    }

    /// What takes the keyboard when the place opens.
    fn keyboard(&self, _cx: &App) -> Option<FocusHandle> {
        None
    }

    /// The id of the chat that is open in it.
    fn open_chat(&self, _cx: &App) -> Option<String> {
        None
    }

    /// Its frame, while something that was sent from here has no answer yet. When the place is
    /// closed meanwhile it goes on until the answer is there.
    fn waits(&self, _cx: &App) -> Option<&Frame> {
        None
    }

    /// What stood in the way of what was sent from here last, in words.
    fn refused(&self, _cx: &App) -> Option<SharedString> {
        None
    }

    /// The name of what is written here, when somebody gave it one. It stands before the words
    /// above once the place is closed. Without one the title of the place does.
    fn called(&self) -> Option<SharedString> {
        None
    }

    /// Whether somebody wrote something here that is nowhere else, so that they find it here
    /// again when it was refused after the place was closed.
    fn has_words(&self) -> bool {
        false
    }
}

/// The words of the first thing that stood in the way.
pub(super) fn first_why(refused: &[Refusal]) -> Option<SharedString> {
    Some(refused.first()?.why.clone().into())
}

/// Any place's view, so that the frame can hold one of each.
pub(super) trait AnyPlace {
    fn view(&self) -> AnyView;
    fn title(&self, cx: &App) -> Option<SharedString>;
    fn buttons(&self, window: &mut Window, cx: &mut App) -> Vec<AnyElement>;
    fn go(&self, place: &Place, cx: &mut App);
    fn beside(&self, side: Option<&Place>, cx: &mut App);
    fn turn(&self, place: &Place, cx: &mut App) -> bool;
    fn heard(&self, news: &WhatsAppNews, cx: &mut App);
    fn dismiss(&self, cx: &mut App) -> bool;
    fn keeps_bar(&self, cx: &App) -> bool;
    fn keyboard(&self, cx: &App) -> Option<FocusHandle>;
    fn open_chat(&self, cx: &App) -> Option<String>;
    /// What [`Frame::gone`] gives, while the place waits for an answer.
    fn waits(&self, cx: &App) -> Option<Rc<Cell<bool>>>;
    fn refused(&self, cx: &App) -> Option<SharedString>;
    fn called(&self, cx: &App) -> Option<SharedString>;
    fn has_words(&self, cx: &App) -> bool;
    /// Does `look` after each change of the place.
    fn watch(&self, look: Box<dyn Fn(&mut App)>, cx: &mut App) -> Subscription;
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

    fn beside(&self, side: Option<&Place>, cx: &mut App) {
        self.update(cx, |view, cx| view.beside(side, cx));
    }

    fn turn(&self, place: &Place, cx: &mut App) -> bool {
        self.update(cx, |view, cx| view.turn(place, cx))
    }

    fn heard(&self, news: &WhatsAppNews, cx: &mut App) {
        self.update(cx, |view, cx| view.heard(news, cx));
    }

    fn dismiss(&self, cx: &mut App) -> bool {
        self.update(cx, |view, cx| view.dismiss(cx))
    }

    fn keeps_bar(&self, cx: &App) -> bool {
        self.read(cx).keeps_bar(cx)
    }

    fn keyboard(&self, cx: &App) -> Option<FocusHandle> {
        self.read(cx).keyboard(cx)
    }

    fn open_chat(&self, cx: &App) -> Option<String> {
        self.read(cx).open_chat(cx)
    }

    fn waits(&self, cx: &App) -> Option<Rc<Cell<bool>>> {
        Some(self.read(cx).waits(cx)?.gone.clone())
    }

    fn refused(&self, cx: &App) -> Option<SharedString> {
        self.read(cx).refused(cx)
    }

    fn called(&self, cx: &App) -> Option<SharedString> {
        let called = self.read(cx).called();
        called.filter(|name| !name.trim().is_empty())
    }

    fn has_words(&self, cx: &App) -> bool {
        self.read(cx).has_words()
    }

    fn watch(&self, look: Box<dyn Fn(&mut App)>, cx: &mut App) -> Subscription {
        cx.observe(self, move |_, cx| look(cx))
    }
}

/// What a place holds of the frame around it: the store, and the way to other places. What
/// it asks for happens right after the place has finished its own work.
#[derive(Clone)]
pub struct Frame {
    view: WeakEntity<WhatsAppView>,
    store: Option<Entity<Store>>,
    /// The place was closed, so what it still does changes nothing in the window.
    gone: Rc<Cell<bool>>,
    /// The view of its place. `None` for a dialog that a place made, and outside of WhatsApp.
    of: Rc<Cell<Option<EntityId>>>,
    /// The workspace its place was opened in, as [`Store::world`] counts them.
    world: Option<u64>,
}

impl Frame {
    pub(super) fn new(view: WeakEntity<WhatsAppView>, store: Option<Entity<Store>>) -> Self {
        let (gone, of) = (Rc::default(), Rc::default());
        Self {
            view,
            store,
            gone,
            of,
            world: None,
        }
    }

    /// The same frame for a place that is opened now.
    pub(super) fn opened_now(mut self, cx: &App) -> Self {
        self.world = self.store.as_ref().map(|store| store.read(cx).world());
        self
    }

    /// Lets the frame know the view of its place, once that is made.
    pub(super) fn is_of(&self, view: EntityId) {
        self.of.set(Some(view));
    }

    /// The same frame for a dialog that a place makes itself, which can be closed before the
    /// place is.
    pub fn for_dialog(&self) -> Self {
        Self::new(self.view.clone(), self.store.clone())
    }

    /// The frame of something that reads the workspace and opens no places.
    pub fn of_store(store: Option<Entity<Store>>) -> Self {
        Self::new(WeakEntity::new_invalid(), store)
    }

    /// The frame of WhatsApp for something outside of its view, such as a ringing call.
    pub fn of(view: &Entity<WhatsAppView>, cx: &App) -> Self {
        Self::new(view.downgrade(), view.read(cx).store().cloned())
    }

    /// The workspace's store, when the window has one.
    pub fn store(&self) -> Option<&Entity<Store>> {
        self.store.as_ref()
    }

    /// The workspace its place was opened in. By the time the place is closed another one may
    /// be open.
    pub fn world(&self) -> Option<u64> {
        self.world
    }

    /// Whether its place was closed.
    pub fn is_gone(&self) -> bool {
        self.gone.get()
    }

    /// Opens a place. A tab takes the place of what shows, a page lies over it, a side panel
    /// stands beside its tab or page, and a dialog lies over the window.
    pub fn open(&self, place: Place, cx: &mut App) {
        self.after(cx, |view, cx| view.open(place, cx));
    }

    /// A button that opens a place.
    pub fn opens(&self, id: &'static str, label: &'static str, place: Place) -> Button {
        let frame = self.clone();
        Button::new(id, label).on_click(move |_, _, cx| frame.open(place.clone(), cx))
    }

    /// Opens a dialog whose view the caller made, so that the caller hears what it says.
    pub fn open_dialog<V: PlaceView>(&self, place: Place, dialog: Entity<V>, cx: &mut App) {
        self.after(cx, |view, cx| view.open_dialog(place, dialog, cx));
    }

    /// Leaves WhatsApp for the sheet of something.
    pub fn open_sheet(&self, at: SheetRef, cx: &mut App) {
        self.after(cx, |view, cx| view.tell(WhatsAppEvent::OpenSheet(at), cx));
    }

    /// Opens one of the owner's lists, which is known by its id, in place of WhatsApp. The
    /// row with this key is marked there.
    pub fn open_list(&self, list: String, row: Option<Json>, cx: &mut App) {
        self.after(cx, |view, cx| view.open_list(list, row, cx));
    }

    /// Scrolls a page in Settings to its end, where something has come in.
    pub fn show_end(&self, cx: &mut App) {
        self.after(cx, |view, cx| view.tell(WhatsAppEvent::Grew, cx));
    }

    /// Goes back from a page to what it lies over.
    pub fn back(&self, cx: &mut App) {
        self.after(cx, WhatsAppView::back);
    }

    /// Closes the side panel.
    pub fn close_side(&self, cx: &mut App) {
        self.after(cx, WhatsAppView::close_side);
    }

    /// Closes the dialog.
    pub fn close_dialog(&self, cx: &mut App) {
        self.after(cx, WhatsAppView::close_dialog);
    }

    fn after(
        &self,
        cx: &mut App,
        act: impl FnOnce(&mut WhatsAppView, &mut Context<WhatsAppView>) + 'static,
    ) {
        if self.gone.get() {
            if let Some(store) = self.store.clone() {
                cx.defer(move |cx| leaving::look(&store, cx));
            }
            return;
        }
        let (view, of) = (self.view.clone(), self.of.get());
        cx.defer(move |cx| {
            view.update(cx, |view, cx| view.act(of, act, cx)).ok();
        });
    }
}
