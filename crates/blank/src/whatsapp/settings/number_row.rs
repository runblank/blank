//! One connected number in Settings: where it is used, and what can be done with it.

use blank_protocol::whatsapp::{Number, NumberState};
use blank_theme::ActiveTheme;
use gpui::{AnyElement, Context, FontWeight, Render, Window, div, prelude::*, px};

use super::setting_row;
use crate::whatsapp::{Frame, Place, parts::written_phone};

/// The row of one number.
pub(super) struct NumberRow {
    frame: Frame,
    pub(super) number: Number,
}

impl NumberRow {
    pub(super) fn new(number: Number, frame: Frame) -> Self {
        Self { frame, number }
    }
}

impl NumberRow {
    /// The buttons at the right of the row.
    fn buttons(&self) -> Vec<AnyElement> {
        let number = || self.number.name.clone();
        let opens = |id, label, place| {
            let button = self.frame.opens(id, label, place).plain();
            button.into_any_element()
        };
        let mut buttons = Vec::new();
        if self.number.state == NumberState::Disconnected {
            let again = Some(number());
            buttons.push(opens(
                "number-again",
                "Connect again",
                Place::Connect { again },
            ));
        } else if !self.number.on_phone {
            let (profile, chats, calls) = (number(), number(), number());
            buttons.extend([
                opens(
                    "number-profile",
                    "Profile",
                    Place::Profile { number: profile },
                ),
                opens("number-chats", "Chats", Place::NewChats { number: chats }),
                opens(
                    "number-calls",
                    "Calls",
                    Place::CallSettings { number: calls },
                ),
            ]);
        }
        buttons
    }
}

impl Render for NumberRow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let number = &self.number;
        let name = div()
            .truncate()
            .font_weight(FontWeight::MEDIUM)
            .text_color(colors.ink)
            .child(number.name.clone());
        let place = if number.on_phone {
            "also on your phone"
        } else {
            "only in Blank"
        };
        let username = number.username.as_ref().map(|name| format!("@{name}"));
        let phone = div()
            .flex()
            .gap(px(10.0))
            .child(
                div()
                    .truncate()
                    .child(format!("{}, {place}", written_phone(&number.phone))),
            )
            .when(number.state == NumberState::Disconnected, |this| {
                let off = div().flex_none().text_color(colors.bad);
                this.child(off.child("Disconnected"))
            });
        let words = div()
            .flex_1()
            .min_w_0()
            .text_color(colors.soft)
            .child(name)
            .children(username)
            .child(phone);
        setting_row(14.0, cx).child(words).children(self.buttons())
    }
}
