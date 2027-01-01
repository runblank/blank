//! The button that gives a number another PIN, and the small window under it where the PIN is
//! typed twice.

use blank_protocol::{call, whatsapp::NewPin};
use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles, sizes::CONTROL_HEIGHT};
use blank_whatsapp::{Refusal, rules::numbers::wrong_pin};
use gpui::{
    App, ClickEvent, Context, Div, Entity, Focusable, IntoElement, MouseDownEvent, Pixels, Point,
    Render, SharedString, Subscription, Window, div, prelude::*, px,
};

use crate::{
    actions::Dismiss,
    store::StoreEvent,
    whatsapp::{
        Frame,
        leaving::about,
        parts::{FormFieldEvent, FormText, popup_frame, popup_under, pressed_at},
        write::send::did_not_work,
    },
};

/// How many digits a PIN has.
const DIGITS: usize = 6;

/// How wide the window is.
const WIDTH: f32 = 196.0;

/// The button "Change", and the window while it is open.
pub(super) struct NewPinWindow {
    frame: Frame,
    number: String,
    /// The PIN, and the same once more.
    pins: [Entity<FormText>; 2],
    open: bool,
    /// Where the press was that closed it, so that it doesn't open it again.
    closed_by: Option<Point<Pixels>>,
    refused: Option<Refusal>,
    saving: bool,
    _typed: [Subscription; 2],
}

impl NewPinWindow {
    pub(super) fn new(
        number: String,
        frame: Frame,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let pins = [(); 2].map(|()| {
            cx.new(|cx| {
                FormText::with_input(window, cx, |input| {
                    input.with_hidden().with_max_length(DIGITS)
                })
            })
        });
        let typed = pins.each_ref().map(|pin| {
            cx.subscribe(pin, |this, _, event, cx| {
                if *event == FormFieldEvent::Changed {
                    this.refused = None;
                    cx.notify();
                }
            })
        });
        Self {
            frame,
            number,
            pins,
            open: false,
            closed_by: None,
            refused: None,
            saving: false,
            _typed: typed,
        }
    }

    /// Opens the window with empty fields, or closes it when it is open.
    fn toggle(&mut self, click: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let press = self.closed_by.take();
        let closed = press.is_some_and(|press| pressed_at(click) == Some(press));
        if self.close(cx) || closed {
            return;
        }
        self.open = true;
        window.focus(&self.pins[0].focus_handle(cx), cx);
        cx.notify();
    }

    /// Closes the window and forgets what was typed. Returns whether it was open.
    pub(super) fn close(&mut self, cx: &mut Context<Self>) -> bool {
        for pin in &self.pins {
            pin.update(cx, |pin, cx| pin.set_text("", cx));
        }
        self.refused = None;
        cx.notify();
        std::mem::take(&mut self.open)
    }

    fn typed(&self, cx: &App) -> [String; 2] {
        self.pins
            .each_ref()
            .map(|pin| pin.read(cx).text(cx).to_string())
    }

    /// What is wrong with what was typed or why it wasn't taken, and whether it can be saved.
    fn stands(&self, cx: &App) -> (Option<SharedString>, bool) {
        let [pin, again] = self.typed(cx);
        let wrong = wrong_pin(&pin, &again);
        let ready = wrong.is_none() && pin.len() == DIGITS && pin == again;
        let refused = self.refused.as_ref().map(|refused| refused.why.clone());
        (wrong.map(Into::into).or(refused.map(Into::into)), ready)
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let (_, ready) = self.stands(cx);
        if !ready || self.saving {
            return;
        }
        let [pin, _] = self.typed(cx);
        let with = NewPin {
            number: self.number.clone(),
            pin,
        };
        let Some(store) = self.frame.store().cloned() else {
            return;
        };
        let asked = store.read(cx);
        let Some(told) = asked.whatsapp_ask::<call::WhatsAppChangePin>(with, cx) else {
            return;
        };
        self.saving = true;
        let number = self.number.clone();
        cx.spawn(async move |this, cx| {
            let refused = match told.await {
                // The notice about the number brings the new day.
                Ok(told) if told.done.is_some() => None,
                Ok(told) => told.refused.into_iter().next(),
                Err(_) => Some(did_not_work()),
            };
            let why = refused.as_ref().map(|refused| refused.why.clone());
            let open = this.update(cx, |this, cx| {
                this.saving = false;
                cx.notify();
                let open = this.open;
                match refused {
                    None => _ = this.close(cx),
                    Some(refused) => this.refused = open.then_some(refused),
                }
                open
            });
            if let (false, Some(why)) = (open.unwrap_or_default(), why) {
                let words = about(&number, &why);
                store.update(cx, |_, cx| cx.emit(StoreEvent::NotDone(words)));
            }
        })
        .detach();
        cx.notify();
    }

    fn window(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let colors = cx.theme().colors;
        let (wrong, ready) = self.stands(cx);
        let [pin, again] = self.pins.clone();
        let field = |label: &'static str, pin: Entity<FormText>| -> [Div; 2] {
            let label = div().mt(px(4.0)).text_color(colors.soft).child(label);
            [
                label.text_size(px(12.0)).line_height(px(16.0)),
                div().child(pin),
            ]
        };
        let save = Button::new("save-pin", "Save")
            .full()
            .working(self.saving)
            .disabled(!ready)
            .on_click(cx.listener(|this, _, _, cx| this.save(cx)));
        let wrong = wrong.map(|wrong| div().text_meta().text_color(colors.bad).child(wrong));
        let frame = popup_frame(cx)
            .id("new-pin")
            .on_action(cx.listener(|this, _: &Dismiss, _, cx| {
                this.close(cx);
            }))
            .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                this.closed_by = Some(event.position);
                this.close(cx);
            }))
            .flex()
            .flex_col()
            .gap(px(5.0))
            .w(px(WIDTH))
            .pt(px(8.0))
            .px(px(10.0))
            .pb(px(10.0))
            .children(field("New PIN", pin))
            .children(field("Repeat PIN", again))
            .children(wrong)
            .child(div().mt(px(6.0)).child(save));
        popup_under(CONTROL_HEIGHT, frame)
    }
}

impl Render for NewPinWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let change = Button::new("change-pin", "Change")
            .plain()
            .on_click(cx.listener(Self::toggle));
        let window = self.open.then(|| self.window(cx));
        div().relative().flex_none().child(change).children(window)
    }
}
