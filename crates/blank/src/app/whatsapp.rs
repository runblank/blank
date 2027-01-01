//! WhatsApp in the window: as a view of its own, in its part of Settings, and its dialog
//! over everything.

use std::{cell::Cell, rc::Rc};

use blank_core::{ActionWhatsApp, Json, PersonsStep};
use blank_theme::ActiveTheme;
use blank_ui::{
    ToastTone,
    motion::{Leave, OPEN, Side},
};
use gpui::{
    AnyElement, AnyView, App, Context, Div, Entity, Pixels, Subscription, Window, canvas, div,
    prelude::*, px,
};

use super::BlankWindow;
use crate::attention::ToastAction;
use crate::bar::BarGround;
use crate::settings::SettingsPart;
use crate::store::Store;
use crate::voice_pill::MICROPHONE_OFF;
use crate::whatsapp::{
    Frame, Place, SettingsPane, ShownIn, WhatsAppEvent, WhatsAppView,
    call::bar::{CallBar, CallBarEvent},
    open_step,
};

/// WhatsApp as one window has it. It keeps its tabs and pages while it is closed.
pub(super) struct WindowWhatsApp {
    pub(super) view: Entity<WhatsAppView>,
    /// Its view, while open or fading away.
    layer: Leave<()>,
    /// The row of a ringing call, over every screen.
    call: Entity<CallBar>,
    /// How high that row was last drawn.
    call_height: Rc<Cell<Pixels>>,
    /// Whether Settings opened over it and leads back to it.
    under_settings: bool,
    /// Whether a dialog of it lay over the window when it was last looked at.
    had_dialog: bool,
    _events: [Subscription; 2],
}

impl WindowWhatsApp {
    pub(super) fn new(cx: &mut Context<BlankWindow>) -> Self {
        let view = cx.new(WhatsAppView::new);
        let events = cx.subscribe(&view, |this, _, event: &WhatsAppEvent, cx| match event {
            WhatsAppEvent::Opened => this.follow_whatsapp(cx),
            WhatsAppEvent::OpenSheet(at) => {
                this.close_whatsapp(cx);
                this.open_sheet(at.clone(), cx);
            }
            WhatsAppEvent::List { list, row } => this.open_list_at(list, row.clone(), cx),
            WhatsAppEvent::Grew => {
                if let Some(shown) = this.settings.get() {
                    shown.view.update(cx, |view, cx| view.show_end(cx));
                }
            }
        });
        // The window draws its dialog, so it has to hear when one opens or closes.
        let changes = cx.observe(&view, |this, view, cx| {
            let dialog = view.read(cx).dialog().is_some();
            let closed = std::mem::replace(&mut this.whatsapp.had_dialog, dialog) && !dialog;
            // What it lay over takes the keys back.
            this.refocus_window |= closed && !this.whatsapp.is_open();
            cx.notify();
        });
        Self {
            call: Self::call_bar(&view, cx),
            call_height: Rc::default(),
            view,
            layer: Self::layer(),
            under_settings: false,
            had_dialog: false,
            _events: [events, changes],
        }
    }

    fn call_bar(view: &Entity<WhatsAppView>, cx: &mut Context<BlankWindow>) -> Entity<CallBar> {
        let frame = Frame::of(view, cx);
        let call = cx.new(|cx| CallBar::new(frame, cx));
        cx.observe(&call, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&call, |this, _, event, cx| {
            let (words, tone, action) = match event {
                CallBarEvent::Failed(words) => (words.as_str(), ToastTone::Bad, None),
                CallBarEvent::MicrophoneOff => {
                    let settings = Some(ToastAction::MicrophoneSettings);
                    (MICROPHONE_OFF, ToastTone::Bad, settings)
                }
                CallBarEvent::Elsewhere(words) => (words.as_str(), ToastTone::Plain, None),
            };
            this.show_toast(words, tone, action, cx);
        })
        .detach();
        call
    }

    /// Hands WhatsApp the workspace's store and forgets what it showed of another one.
    pub(super) fn set_store(
        &mut self,
        store: Option<Entity<Store>>,
        cx: &mut Context<BlankWindow>,
    ) {
        self.view.update(cx, |view, cx| view.set_store(store, cx));
        self.call = Self::call_bar(&self.view, cx);
    }

    fn layer() -> Leave<()> {
        Leave::new().appearing(Side::Below, 8.0, OPEN)
    }

    /// Takes the view away at once, for Settings to show in its place.
    fn hide(&mut self) {
        self.layer = Self::layer();
    }

    /// Whether WhatsApp shows as a view of its own.
    pub(super) fn is_open(&self) -> bool {
        self.layer.is_open()
    }

    /// The part of Settings that shows WhatsApp's pages.
    pub(super) fn settings_pane(&self, cx: &mut Context<BlankWindow>) -> Entity<SettingsPane> {
        cx.new(|cx| SettingsPane::new(self.view.clone(), cx))
    }

    /// WhatsApp's view over the workspace.
    pub(super) fn draw(&mut self) -> Option<AnyElement> {
        let view = self.view.clone();
        self.layer
            .draw("whatsapp-leave", Side::None, move |_, _| {
                div().size_full().min_h_0().child(view.clone())
            })
            .map(|layer| {
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .occlude()
                    .child(layer)
                    .into_any_element()
            })
    }
}

impl BlankWindow {
    /// Opens WhatsApp as it was left. Does nothing while it is open or while another screen
    /// holds the window.
    pub fn open_whatsapp(&mut self, cx: &mut Context<Self>) {
        self.whatsapp.view.update(cx, |view, cx| view.show(cx));
    }

    /// Opens one place of WhatsApp, wherever it shows.
    pub fn open_in_whatsapp(&mut self, place: Place, cx: &mut Context<Self>) {
        self.whatsapp
            .view
            .update(cx, |view, cx| view.open(place, cx));
    }

    /// Opens the chat or the template that an action on a sheet or page is for.
    pub(super) fn write_on_whatsapp(&mut self, whom: &ActionWhatsApp, cx: &mut Context<Self>) {
        let frame = Frame::of(&self.whatsapp.view, cx);
        crate::sheet_whatsapp::write_to(whom, &frame, cx);
    }

    /// Opens the place where a person does what a row on Today asks for.
    pub(super) fn open_persons_step(&mut self, step: &PersonsStep, cx: &mut Context<Self>) {
        let frame = Frame::of(&self.whatsapp.view, cx);
        open_step(step, &frame, cx);
    }

    /// Opens one of the owner's lists. A `row` is marked, and nothing that was looked for in
    /// the list before hides it.
    fn open_list_at(&mut self, list: &str, row: Option<Json>, cx: &mut Context<Self>) {
        if row.is_some() {
            self.chosen_scopes.remove(list);
            if let Some(choices) = self.chosen_finds.borrow_mut().get_mut(list) {
                choices.search.clear();
                choices.filters.clear();
            }
        }
        self.go_to(blank_core::Place::List(list.to_string()), cx);
        if let Some(row) = row {
            self.list.update(cx, |list, cx| {
                list.sync_choices_from_outside(cx);
                list.seek_row(row);
            });
        }
    }

    /// Shows the place WhatsApp has open where it belongs: in its view or in Settings.
    fn follow_whatsapp(&mut self, cx: &mut Context<Self>) {
        if self.preview || self.moving.is_some() || self.sign_in_screen(cx).is_some() {
            return;
        }
        match self.whatsapp.view.read(cx).shown_in() {
            ShownIn::Window => {
                let from_settings = self.settings.is_open();
                if !self.whatsapp.is_open() {
                    self.close_covers(cx);
                    self.make_room(cx);
                    if from_settings {
                        self.whatsapp.layer.skip_next_appear();
                    }
                    self.whatsapp.layer.show(());
                }
                self.whatsapp.under_settings = false;
            }
            ShownIn::Settings => {
                if let Some(open) = self.settings.get() {
                    open.view
                        .update(cx, |view, cx| view.open_on(SettingsPart::WhatsApp, cx));
                    self.whatsapp.hide();
                } else {
                    self.open_settings_on(Some(SettingsPart::WhatsApp), cx);
                }
            }
            ShownIn::OverSettings => self.whatsapp.layer.show(()),
        }
        cx.notify();
    }

    /// Closes WhatsApp and shows the workspace under it.
    pub fn close_whatsapp(&mut self, cx: &mut Context<Self>) {
        if self.whatsapp.is_open() {
            self.whatsapp.layer.close(cx);
            self.screen_still();
            self.skip_hidden_pane();
            self.refocus_window = true;
        }
    }

    /// Takes WhatsApp away for something else that takes the window.
    pub(super) fn leave_whatsapp(&mut self, cx: &mut Context<Self>) {
        if self.whatsapp.is_open() {
            self.whatsapp.layer.close(cx);
        }
        self.whatsapp.under_settings = false;
        self.whatsapp
            .view
            .update(cx, |view, cx| view.leave_settings(cx));
    }

    /// Puts WhatsApp under Settings, where Settings leads back to.
    pub(super) fn put_whatsapp_under_settings(&mut self) {
        if self.whatsapp.is_open() {
            self.whatsapp.hide();
            self.whatsapp.under_settings = true;
        }
    }

    /// Whether Settings leads back to WhatsApp.
    pub(super) fn whatsapp_is_under_settings(&self) -> bool {
        self.whatsapp.under_settings
    }

    /// Shows WhatsApp again when Settings that lay over it closes.
    pub(super) fn whatsapp_after_settings(&mut self, cx: &mut Context<Self>) {
        let back = std::mem::take(&mut self.whatsapp.under_settings);
        self.whatsapp
            .view
            .update(cx, |view, cx| view.leave_settings(cx));
        if back {
            self.whatsapp.layer.skip_next_appear();
            self.whatsapp.layer.show(());
            cx.notify();
        }
    }

    /// Whether the WhatsApp part of Settings shows.
    pub(super) fn whatsapp_in_settings(&self, cx: &App) -> bool {
        !self.whatsapp.is_open()
            && self
                .settings
                .get()
                .is_some_and(|open| open.view.read(cx).shows(SettingsPart::WhatsApp))
    }

    /// Lets WhatsApp know whether the window shows it, so that what goes on there by itself
    /// takes the window only from where somebody waits for it.
    pub(super) fn whatsapp_in_sight(&self, cx: &mut Context<Self>) {
        let in_sight = self.whatsapp.is_open() || self.whatsapp_in_settings(cx);
        let view = self.whatsapp.view.clone();
        view.update(cx, |view, _| view.set_in_sight(in_sight));
    }

    /// Whether what is open takes the keys that would go to the bar.
    pub(super) fn bar_is_covered(&self, cx: &App) -> bool {
        let settings =
            self.settings.is_open() && !self.whatsapp.is_open() && !self.whatsapp_in_settings(cx);
        let whatsapp = self.whatsapp.view.read(cx);
        let dialog = whatsapp.dialog().is_some() && !whatsapp.dialog_keeps_bar(cx);
        settings || dialog || self.mail.is_open()
    }

    /// Whether the top bar marks WhatsApp, and whether it marks Settings.
    pub(super) fn marks_at_the_end(&self, cx: &App) -> (bool, bool) {
        if self.whatsapp.is_open() {
            let settings = self.whatsapp.view.read(cx).marks_settings();
            (!settings, settings)
        } else {
            (false, self.settings.is_open())
        }
    }

    /// Escape inside WhatsApp: closes the topmost thing there. Returns whether there was one.
    pub(super) fn dismiss_in_whatsapp(&mut self, cx: &mut Context<Self>) -> bool {
        let here = self.whatsapp_shows(cx);
        let view = self.whatsapp.view.clone();
        here && view.update(cx, |view, cx| view.dismiss(cx))
    }

    /// Whether WhatsApp is what one sees: its view, its page in Settings or a dialog of it.
    fn whatsapp_shows(&self, cx: &App) -> bool {
        let here = self.whatsapp.is_open()
            || self.whatsapp_in_settings(cx)
            || self.whatsapp.view.read(cx).dialog().is_some();
        here && !self.upgrade.is_open()
    }

    /// Leaves an arrow key or Enter to WhatsApp while it shows: its menus and tables take
    /// them where they have the keyboard. Returns whether it shows.
    pub(super) fn key_goes_to_whatsapp(&self, cx: &mut Context<Self>) -> bool {
        let shows = self.whatsapp_shows(cx);
        if shows {
            cx.propagate();
        }
        shows
    }

    /// The row of a call above the bar, with what the bar stands on then.
    pub(super) fn call_row(&self, bar_showing: bool, cx: &mut Context<Self>) -> Option<Div> {
        let call = self.whatsapp.call.clone();
        let open = self.whatsapp.is_open();
        let open_chat = open.then(|| self.whatsapp.view.read(cx).open_chat(cx));
        call.update(cx, |call, _| call.set_open_chat(open_chat.flatten()));
        let shows = call.read(cx).shows();
        let ground = if self.whatsapp_keeps_bar(cx) {
            BarGround::Dialog
        } else if shows {
            BarGround::Call
        } else {
            BarGround::Window
        };
        let bar = self.bar.clone();
        cx.defer(move |cx| bar.update(cx, |bar, cx| bar.set_ground(ground, cx)));
        let colors = cx.theme().colors;
        let height = self.whatsapp.call_height.clone();
        if !shows {
            height.set(px(0.0));
        }
        shows.then(|| {
            div()
                .relative()
                .flex()
                .flex_none()
                .flex_col()
                .px(px(16.0))
                .pt(px(8.0))
                .when(!bar_showing, |this| this.pb(px(12.0)))
                .border_t_1()
                .border_color(colors.line)
                .bg(colors.bg)
                .child(call)
                .child(
                    canvas(
                        move |bounds, _, _| height.set(bounds.size.height),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
        })
    }

    /// How high the row of a call is, for what floats above it.
    pub(super) fn call_height(&self) -> Pixels {
        self.whatsapp.call_height.get()
    }

    /// Whether WhatsApp's dialog lies under the bar, which stays in use.
    pub(super) fn whatsapp_keeps_bar(&self, cx: &App) -> bool {
        self.whatsapp.view.read(cx).dialog_keeps_bar(cx)
    }

    /// The dialog WhatsApp has open. It takes the keyboard also where WhatsApp doesn't show.
    pub(super) fn whatsapp_dialog(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyView> {
        let dialog = self.whatsapp.view.read(cx).dialog()?;
        let view = self.whatsapp.view.clone();
        view.update(cx, |view, cx| view.give_keyboard(window, cx));
        Some(dialog)
    }
}
