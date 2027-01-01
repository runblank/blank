//! WhatsApp in the window, as a view of its own.

use blank_ui::motion::{Leave, OPEN, Side};
use gpui::{AnyElement, Context, Entity, Subscription, div, prelude::*};

use super::BlankWindow;
use crate::store::Store;
use crate::whatsapp::{WhatsAppEvent, WhatsAppView};

/// WhatsApp as one window has it. It keeps its tabs and pages while it is closed.
pub(super) struct WindowWhatsApp {
    pub(super) view: Entity<WhatsAppView>,
    /// Its view, while open or fading away.
    layer: Leave<()>,
    _events: [Subscription; 2],
}

impl WindowWhatsApp {
    pub(super) fn new(cx: &mut Context<BlankWindow>) -> Self {
        let view = cx.new(WhatsAppView::new);
        let events = cx.subscribe(&view, |this, _, event: &WhatsAppEvent, cx| match event {
            WhatsAppEvent::Opened => this.follow_whatsapp(cx),
        });
        // The window draws its dialog, so it has to hear when one opens or closes.
        let changes = cx.observe(&view, |_, _, cx| cx.notify());
        Self {
            view,
            layer: Self::layer(),
            _events: [events, changes],
        }
    }

    /// Hands WhatsApp the workspace's store and forgets what it showed of another one.
    pub(super) fn set_store(
        &mut self,
        store: Option<Entity<Store>>,
        cx: &mut Context<BlankWindow>,
    ) {
        self.view.update(cx, |view, cx| view.set_store(store, cx));
    }

    fn layer() -> Leave<()> {
        Leave::new().appearing(Side::Below, 8.0, OPEN)
    }

    /// Whether WhatsApp shows as a view of its own.
    pub(super) fn is_open(&self) -> bool {
        self.layer.is_open()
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

    /// Shows WhatsApp over the workspace when it opened a place.
    fn follow_whatsapp(&mut self, cx: &mut Context<Self>) {
        if self.preview || self.moving.is_some() || self.sign_in_screen(cx).is_some() {
            return;
        }
        if !self.whatsapp.is_open() {
            self.close_covers(cx);
            self.make_room(cx);
            self.whatsapp.layer.show(());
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
    }

    /// Escape inside WhatsApp: closes the topmost thing there. Returns whether there was one.
    pub(super) fn dismiss_in_whatsapp(&mut self, cx: &mut Context<Self>) -> bool {
        let view = self.whatsapp.view.clone();
        let here = self.whatsapp.is_open() || view.read(cx).dialog().is_some();
        here && !self.upgrade.is_open() && view.update(cx, |view, cx| view.dismiss(cx))
    }
}
