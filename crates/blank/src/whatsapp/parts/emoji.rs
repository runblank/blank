//! The few emoji a message can be given with one click. The computer's own list has the rest.

use blank_theme::ActiveTheme;
use gpui::{
    ClickEvent, Context, EventEmitter, FocusHandle, KeyDownEvent, MouseDownEvent, Pixels, Point,
    Render, Window, div, prelude::*, px,
};

use super::popup::{popup_frame, popup_under, pressed_at};

const EMOJI: [[&str; 6]; 2] = [
    ["😊", "🙏", "👍", "🎉", "✨", "🏠"],
    ["🛠️", "📅", "📍", "💬", "✅", "❤️"],
];

/// The emoji that was clicked. The menu is closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EmojiPicked(pub &'static str);

/// The open part under an emoji button. Put it beside the button, in a box that is
/// `relative()`, and call [`EmojiMenu::toggle`] from the button.
pub struct EmojiMenu {
    emoji: [[&'static str; 6]; 2],
    under: f32,
    open: bool,
    focus: FocusHandle,
    closed_by: Option<Point<Pixels>>,
}

impl EmojiMenu {
    /// A closed menu under a button `under` high.
    pub fn new(under: f32, cx: &mut Context<Self>) -> Self {
        Self {
            emoji: EMOJI,
            under,
            open: false,
            focus: cx.focus_handle(),
            closed_by: None,
        }
    }

    /// Offers these instead.
    pub fn with(mut self, emoji: [[&'static str; 6]; 2]) -> Self {
        self.emoji = emoji;
        self
    }

    /// Opens the menu, or closes it when it is open.
    pub fn toggle(&mut self, click: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let press = self.closed_by.take();
        let closed = press.is_some_and(|press| pressed_at(click) == Some(press));
        self.open = !self.open && !closed;
        if self.open {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.open = false;
        cx.notify();
    }
}

impl EventEmitter<EmojiPicked> for EmojiMenu {}

impl Render for EmojiMenu {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.open {
            return div().into_any_element();
        }
        let hover = cx.theme().colors.hover;
        let rows = self.emoji.map(|row| {
            div().flex().children(row.map(|emoji| {
                div()
                    .id(emoji)
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(30.0))
                    .rounded(px(5.0))
                    .text_size(px(17.0))
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.close(cx);
                        cx.emit(EmojiPicked(emoji));
                    }))
                    .child(emoji)
            }))
        });
        let frame = popup_frame(cx)
            .id("emoji")
            .p(px(6.0))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.close(cx);
                    cx.stop_propagation();
                }
            }))
            .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                this.closed_by = Some(event.position);
                this.close(cx);
            }))
            .children(rows);
        popup_under(self.under, frame).into_any_element()
    }
}
