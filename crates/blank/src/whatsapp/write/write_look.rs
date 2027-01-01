//! How the box under a chat looks.

use blank_theme::ActiveTheme;
use blank_ui::{
    Button, TextStyles, icons,
    sizes::{CONTROL_HEIGHT, CORNER_CONTAINER},
};
use gpui::{
    Context, Div, Focusable, FontWeight, IntoElement, Render, Window, div, prelude::*, px, svg,
};

use super::{attached::answers_row, choose_template::ChooseTemplate, write_box::WriteBox};
use crate::whatsapp::{
    Place,
    parts::{Notice, NoticeSign, amount::count},
};

impl WriteBox {
    /// The frame of the box, with what stands in it from top to bottom.
    fn frame(&self, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        div()
            .flex()
            .flex_col()
            .flex_none()
            .mt(px(4.0))
            .mx(px(14.0))
            .mb(px(12.0))
            .border_1()
            .border_color(colors.edge)
            .rounded(px(CORNER_CONTAINER))
            .bg(colors.field)
            .text_body()
            .text_color(colors.ink)
    }

    /// The line at the bottom, which begins with the number the message comes from.
    fn bottom(&self, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let number = div()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(colors.ink);
        let number = number.child(self.from());
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .h(px(CONTROL_HEIGHT + 8.0))
            .pb(px(8.0))
            .pl(px(12.0))
            .pr(px(8.0))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .gap(px(3.0))
                    .text_color(colors.soft)
                    .child("From")
                    .child(number)
                    .child(
                        svg()
                            .data(icons::CHEVRON_DOWN)
                            .size(px(15.0))
                            .text_color(colors.soft),
                    ),
            )
    }

    fn choose_template(&self, cx: &mut Context<Self>) -> Button {
        Button::new("choose-template", "Choose a template").on_click(cx.listener(
            |this, _, _, cx| {
                let Some(chat) = this.to() else {
                    return;
                };
                let (to, frame, new) = (chat.clone(), this.frame.clone(), this.new.clone());
                let dialog = cx.new(|cx| ChooseTemplate::new(to, frame, cx).writing_to(new));
                this.frame
                    .open_dialog(Place::ChooseTemplate { chat }, dialog, cx);
            },
        ))
    }

    /// The box while only a template can be sent.
    fn closed(&self, cx: &mut Context<Self>) -> Div {
        let wrote = match &self.chat {
            Some(chat) => chat.is_group || chat.customer_wrote_at.is_some(),
            None => false,
        };
        let why = match wrote {
            true => {
                "No message from them in the last 24 hours. Until they reply, you can only send a \
                 template."
            }
            false => {
                "They haven't written to you yet. Until they reply, you can only send a template."
            }
        };
        let notice = Notice::new(why).sign(NoticeSign::Clock).large();
        let bottom = self.bottom(cx).child(self.choose_template(cx));
        self.frame(cx).child(over(notice)).child(bottom)
    }

    /// A button with only an icon at the bottom of the box.
    fn tool(id: &'static str, icon: &'static [u8]) -> Button {
        Button::new(id, "").quiet().soft().icon_only(icon)
    }

    fn tools(&self) -> Div {
        let emoji = self.emoji.clone();
        let smile = Self::tool("emoji", icons::SMILE).on_click(move |click, window, cx| {
            emoji.update(cx, |emoji, cx| emoji.toggle(click, window, cx));
        });
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(div().relative().child(smile).child(self.emoji.clone()))
    }

    /// The box while anything can be written.
    fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let field = self.field(window, cx);
        if std::mem::take(&mut self.hold) {
            let focus = field.focus_handle(cx);
            window.focus(&focus, cx);
        }
        field.update(cx, |field, cx| field.set_placeholder("Write a message", cx));
        let answers = self.beside.answers.as_ref().map(|(_, quoted)| {
            let off = cx.listener(|this, _, _, cx| {
                this.beside.answers = None;
                cx.notify();
            });
            answers_row(quoted, off, cx)
        });
        let words = div().pt(px(10.0)).px(px(12.0)).pb(px(8.0)).child(field);
        let refused = self.refused.iter();
        let refused = refused.map(|refusal| over(Notice::new(refusal.why.clone())));
        let refused: Vec<Div> = refused.collect();
        let too_long = self.too_long(cx).map(|(letters, most)| {
            div()
                .text_size(px(12.0))
                .text_color(cx.theme().colors.bad)
                .child(format!(
                    "{} of {} letters",
                    count(letters as u64),
                    count(most as u64)
                ))
        });
        let send = Button::new("send-message", "Send")
            .disabled(!self.can_send(cx))
            .on_click(cx.listener(|this, _, window, cx| {
                this.send(cx);
                if let Some(words) = &this.words {
                    let focus = words.focus_handle(cx);
                    window.focus(&focus, cx);
                }
            }));
        let bottom = self.bottom(cx).child(self.tools());
        self.frame(cx)
            .children(answers)
            .children(refused)
            .child(words)
            .child(bottom.children(too_long).child(send))
    }
}

/// A notice with the room around it that it has in the box.
fn over(notice: Notice) -> Div {
    div().mt(px(8.0)).mx(px(8.0)).mb(px(10.0)).child(notice)
}

impl Render for WriteBox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.to().is_none() {
            return div();
        }
        if self.is_open() {
            return self.open(window, cx);
        }
        self.closed(cx)
    }
}
