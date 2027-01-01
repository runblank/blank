//! What the windows that write about an order have in common: who they write to, and the phone
//! beside the form.

use blank_theme::ActiveTheme;
use blank_ui::{Button, whatsapp::Phone};
use gpui::{
    AnyElement, App, Context, EventEmitter, FocusHandle, Subscription, Task, div, prelude::*, px,
};

use crate::whatsapp::{
    Frame, PlaceView,
    parts::Dialog,
    write::{
        say::Sent,
        to_whom::{ToWhom, once_known},
    },
};

/// How high these windows are.
const HEIGHT: f32 = 640.0;

/// What is on its way out of such a window.
pub struct Outgoing {
    pub frame: Frame,
    pub focus: FocusHandle,
    /// The id of the chat, or the phone number of the person.
    chat: Option<String>,
    pub to: Option<ToWhom>,
    known: Option<Subscription>,
    reading: Option<Task<()>>,
}

impl Outgoing {
    pub fn new(frame: Frame, focus: FocusHandle) -> Self {
        Self {
            frame,
            focus,
            chat: None,
            to: None,
            known: None,
            reading: None,
        }
    }

    /// The name over the chat on the customer's phone.
    pub fn business(&self) -> String {
        let to = self.to.as_ref();
        to.map(ToWhom::business_name).unwrap_or_default()
    }

    /// The window, `width` wide: the form and the phone.
    pub fn window(
        &self,
        title: &'static str,
        width: f32,
        form: Vec<AnyElement>,
        phone: Phone,
        cx: &App,
    ) -> Dialog {
        let colors = cx.theme().colors;
        let form = div()
            .id("order-form")
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .pt(px(16.0))
            .px(px(20.0))
            .pb(px(20.0))
            .gap(px(16.0))
            .children(form.into_iter().map(|cell| div().flex_none().child(cell)));
        let phone = div()
            .flex_none()
            .w(px(292.0))
            .h_full()
            .pt(px(12.0))
            .border_l_1()
            .border_color(colors.line)
            .bg(colors.band)
            .child(phone);
        let (close, cancel) = (self.frame.clone(), self.frame.clone());
        Dialog::new(title, &self.focus, move |_, cx| close.close_dialog(cx))
            .size(width, HEIGHT)
            .child(div().flex().flex_1().min_h_0().child(form).child(phone))
            .footer(div().flex_1())
            .footer(
                Button::new("order-cancel", "Cancel")
                    .plain()
                    .on_click(move |_, _, cx| cancel.close_dialog(cx)),
            )
    }
}

/// A window that writes about an order.
pub trait AboutOrder: PlaceView + EventEmitter<Sent> {
    fn out(&mut self) -> &mut Outgoing;

    /// It is known now who the window writes to.
    fn met(&mut self, cx: &mut Context<Self>);

    /// Finds out who it writes to, by the id of a chat or a phone number.
    fn write_to(&mut self, chat: String, cx: &mut Context<Self>) {
        self.out().chat = Some(chat);
        let store = self.out().frame.store().cloned();
        let known = once_known(store, self, cx, Self::read_chat);
        self.out().known = known;
    }

    fn read_chat(&mut self, cx: &mut Context<Self>) {
        let out = self.out();
        let (Some(store), Some(chat)) = (out.frame.store(), &out.chat) else {
            return;
        };
        let to = ToWhom::read(store, chat, cx);
        out.reading = Some(cx.spawn(async move |this, cx| {
            let to = to.await;
            this.update(cx, |this, cx| {
                this.out().to = to;
                this.met(cx);
                cx.notify();
            })
            .ok();
        }));
    }
}
