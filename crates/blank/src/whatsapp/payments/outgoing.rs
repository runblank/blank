//! What the windows that write about an order have in common: who they write to, what stood in
//! the way, and the phone beside the form.

use blank_protocol::whatsapp::{Part, WhatsAppNews};
use blank_theme::ActiveTheme;
use blank_ui::{Button, whatsapp::Phone};
use blank_whatsapp::{Function, Refusal, refusals::chats::only_a_template};
use gpui::{
    AnyElement, App, Context, EventEmitter, FocusHandle, FontWeight, SharedString, Subscription,
    Task, div, prelude::*, px,
};

use crate::whatsapp::{
    Frame, PlaceView,
    frame::first_why,
    parts::{Dialog, Notice, NoticeSign, when::unix_now},
    write::{
        say::Sent,
        send::run,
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
    /// What stood in the way when it was sent.
    refused: Vec<Refusal>,
    known: Option<Subscription>,
    reading: Option<Task<()>>,
    sending: Option<Task<()>>,
}

impl Outgoing {
    pub fn new(frame: Frame, focus: FocusHandle) -> Self {
        Self {
            frame,
            focus,
            chat: None,
            to: None,
            refused: Vec::new(),
            known: None,
            reading: None,
            sending: None,
        }
    }

    /// Its frame, while it is on its way.
    pub fn waits(&self) -> Option<&Frame> {
        self.sending.as_ref().map(|_| &self.frame)
    }

    /// What stood in the way when it was sent, in words.
    pub fn why(&self) -> Option<SharedString> {
        first_why(&self.refused)
    }

    /// It is known who it goes to, and nothing is on its way yet.
    pub fn is_free(&self) -> bool {
        self.to.is_some() && self.sending.is_none()
    }

    /// They haven't written for 24 hours, so Meta lets nothing about an order through.
    fn is_closed(&self) -> bool {
        self.to.as_ref().is_some_and(|to| {
            let until = to.chat.can_write_until;
            until.is_none_or(|until| until <= unix_now())
        })
    }

    /// Something was changed, so what was refused is about something else.
    pub fn changed(&mut self) {
        self.refused.clear();
    }

    /// The button that sends it, when it is `ready`.
    pub fn send_button(&self, ready: bool) -> Button {
        Button::new("order-send", "Send")
            .working(self.sending.is_some())
            .disabled(!(ready && self.is_free()) || self.is_closed())
    }

    /// The name over the chat on the customer's phone.
    pub fn business(&self) -> String {
        let to = self.to.as_ref();
        to.map(ToWhom::business_name).unwrap_or_default()
    }

    /// The window, `width` wide: the form with what was refused over it, and the phone.
    pub fn window(
        &self,
        title: &'static str,
        width: f32,
        form: Vec<AnyElement>,
        phone: Phone,
        send: Button,
        cx: &App,
    ) -> Dialog {
        let colors = cx.theme().colors;
        let refused = self.refused.iter().map(|refusal| refusal.why.clone());
        let closed = self.refused.is_empty() && self.is_closed();
        let closed = closed.then(|| Notice::new(only_a_template().why).sign(NoticeSign::Clock));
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
            .children(closed)
            .children(refused.map(Notice::new))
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
        let from = self.to.as_ref().map(|to| {
            let number = div().font_weight(FontWeight::SEMIBOLD);
            div()
                .flex()
                .gap(px(4.0))
                .text_color(colors.soft)
                .child("From")
                .child(number.child(to.chat.number.clone()))
        });
        let (close, cancel) = (self.frame.clone(), self.frame.clone());
        Dialog::new(title, &self.focus, move |_, cx| close.close_dialog(cx))
            .size(width, HEIGHT)
            .child(div().flex().flex_1().min_h_0().child(form).child(phone))
            .footer(div().flex_1().children(from))
            .footer(
                Button::new("order-cancel", "Cancel")
                    .plain()
                    .on_click(move |_, _, cx| cancel.close_dialog(cx)),
            )
            .footer(send)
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
                let out = this.out();
                let first = out.to.is_none();
                out.to = to.or(out.to.take());
                if first {
                    this.met(cx);
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// The customer may have written meanwhile, so that it can go out after all.
    fn chats_changed(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Chats) && self.out().is_closed() {
            self.read_chat(cx);
        }
    }

    /// Runs the function that sends it, and closes the window once it is done.
    fn send_with<F: Function>(&mut self, with: &F::With, cx: &mut Context<Self>)
    where
        F::Gives: Send + 'static,
    {
        let out = self.out();
        let Some(store) = out.frame.store().filter(|_| out.sending.is_none()) else {
            return;
        };
        let sent = run::<F>(store, with, cx);
        out.sending = Some(cx.spawn(async move |this, cx| {
            let refused = sent.await;
            this.update(cx, |this, cx| {
                let out = this.out();
                out.sending = None;
                let done = refused.is_empty();
                out.refused = refused;
                if done {
                    let frame = out.frame.clone();
                    cx.emit(Sent);
                    frame.close_dialog(cx);
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }
}
