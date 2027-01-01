//! What is asked under a button before something is deleted.

use blank_ui::{Button, sizes::CONTROL_HEIGHT};
use gpui::{
    Context, EventEmitter, FocusHandle, IntoElement, KeyDownEvent, MouseDownEvent, Render,
    SharedString, Window, div, prelude::*, px,
};

use crate::whatsapp::parts::{popup_frame, popup_under};

/// How wide the question is.
const WIDTH: f32 = 252.0;

/// The question was answered with its button.
pub struct Confirmed;

/// A question with one button. Put it after the button it stands under, in a box that is
/// `relative()`. A click beside it or Escape closes it.
pub struct Question {
    /// What it says and what its button says, while it is open.
    open: Option<(SharedString, SharedString)>,
    focus: FocusHandle,
}

impl EventEmitter<Confirmed> for Question {}

impl Question {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            open: None,
            focus: cx.focus_handle(),
        }
    }

    pub fn ask(
        &mut self,
        words: impl Into<SharedString>,
        button: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open = Some((words.into(), button.into()));
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Closes the question. Returns whether it was open.
    pub fn close(&mut self, cx: &mut Context<Self>) -> bool {
        cx.notify();
        self.open.take().is_some()
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        if self.close(cx) {
            cx.emit(Confirmed);
        }
    }
}

impl Render for Question {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some((words, button)) = self.open.clone() else {
            return div();
        };
        let button = Button::new("question-confirm", button).plain().full();
        let popup = popup_frame(cx)
            .id("question")
            .track_focus(&self.focus)
            .w(px(WIDTH))
            .pt(px(8.0))
            .px(px(10.0))
            .pb(px(10.0))
            .line_height(px(19.0))
            .child(div().mb(px(9.0)).child(words))
            .child(button.on_click(cx.listener(|this, _, _, cx| this.confirm(cx))))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.close(cx);
                    cx.stop_propagation();
                }
            }))
            .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.close(cx);
            }));
        // It stands behind the button, and its popup counts from where the button begins.
        let corner = div().absolute().top_0().left_0();
        corner.child(popup_under(CONTROL_HEIGHT, popup))
    }
}
