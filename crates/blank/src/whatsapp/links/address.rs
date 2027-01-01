//! The address of a link in a field, with the button that copies it.

use std::time::Duration;

use blank_theme::ActiveTheme;
use blank_ui::{TextStyles, icons};
use gpui::{
    ClipboardItem, Context, IntoElement, Render, SharedString, Task, Window, div, prelude::*, px,
    svg,
};

use crate::whatsapp::parts::{FieldLook, form_frame};

/// How long the button says that the address was copied.
const COPIED: Duration = Duration::from_millis(1400);

/// A field with an address, which can be copied but not changed.
#[derive(Default)]
pub struct Address {
    address: SharedString,
    /// Runs while the button says "Copied".
    copied: Option<Task<()>>,
}

impl Address {
    pub fn set(&mut self, address: &str, cx: &mut Context<Self>) {
        if self.address != address {
            self.address = address.to_string().into();
            self.copied = None;
            cx.notify();
        }
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(self.address.to_string()));
        self.copied = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED).await;
            this.update(cx, |this, cx| {
                this.copied = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }
}

impl Render for Address {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let blue = cx.theme().colors.wait;
        let shown = self.address.trim_start_matches("https://").to_string();
        let button = div()
            .id("copy-address")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(5.0))
            .ml(px(10.0))
            .cursor_pointer()
            .text_strong()
            .text_color(blue)
            .on_click(cx.listener(|this, _, _, cx| this.copy(cx)));
        let button = match self.copied {
            Some(_) => {
                let check = svg().data(icons::CHECK).size(px(14.0)).text_color(blue);
                button.child(check.flex_none()).child("Copied")
            }
            None => button.child("Copy"),
        };
        form_frame(FieldLook::default(), false, cx)
            .h(px(30.0))
            .px(px(9.0))
            .child(div().flex_1().min_w_0().truncate().child(shown))
            .child(button)
    }
}
