//! What the window has to say, over the last row of the sidebar.

use blank_theme::ActiveTheme;
use gpui::{AnyElement, Context, Div, SharedString, Stateful, div, prelude::*, px};

use super::{RING, SIDE, Sidebar, SidebarEvent, pressable};
use crate::motion::Appear;
use crate::sizes::CORNER_CONTROL;
use crate::{Button, Mark, MarkKind, TextStyles};

/// How large the mark before the words is.
const MARK: f32 = 14.0;
/// How high the button is.
const BUTTON: f32 = 26.0;

/// One thing the window has to say. It has a button, or is pressed itself, or only says it.
#[derive(Clone, Debug, PartialEq)]
pub struct SidebarNote {
    words: SharedString,
    button: Option<SharedString>,
    pressed: bool,
    off: bool,
}

impl SidebarNote {
    pub fn new(words: impl Into<SharedString>) -> Self {
        Self {
            words: words.into(),
            button: None,
            pressed: false,
            off: false,
        }
    }

    /// Puts a button with this word beside it.
    pub fn button(mut self, word: impl Into<SharedString>) -> Self {
        self.button = Some(word.into());
        self
    }

    /// Lets a press on the words do what there is to do.
    pub fn pressed(mut self) -> Self {
        self.pressed = true;
        self
    }

    /// Another note fades in, the same one stays as it is.
    fn id(&self) -> SharedString {
        format!("sidebar-note:{}", self.words).into()
    }

    /// Takes no press for now.
    pub fn off(mut self, off: bool) -> Self {
        self.off = off;
        self
    }
}

impl Sidebar {
    fn note_button(&self, note: &SidebarNote, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let button = Button::new("sidebar-note-button", note.button.clone()?)
            .plain()
            .low(BUTTON)
            .disabled(note.off);
        Some(
            pressable("sidebar-note-press", cx)
                .flex_none()
                .m(px(-RING))
                .rounded(px(CORNER_CONTROL + RING))
                .occlude()
                .when(!note.off, |this| {
                    this.on_click(cx.listener(|_, _, _, cx| cx.emit(SidebarEvent::NotePressed)))
                })
                .child(button),
        )
    }

    /// The note over the last row.
    pub(super) fn note(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let colors = cx.theme().colors;
        let note = self.content.note.as_ref()?;
        let words = div()
            .flex_1()
            .min_w_0()
            .text_body()
            .text_color(colors.ink)
            .child(note.words.clone());
        let mark = Mark::new(MarkKind::Look).size(MARK);
        let row = div().flex().gap(px(SIDE));
        let drawn = if note.pressed {
            div().px(px(SIDE)).pt(px(6.0)).pb(px(7.0)).child(
                pressable("sidebar-note", cx)
                    .rounded(px(CORNER_CONTROL))
                    .py(px(4.0 - RING))
                    .px(px(SIDE - RING))
                    .cursor_pointer()
                    .hover(|style| style.bg(colors.band_over))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(SidebarEvent::NotePressed)))
                    .child(row.items_center().child(mark).child(words)),
            )
        } else {
            let button = self.note_button(note, cx);
            div().px(px(2.0 * SIDE)).py(px(11.0)).child(
                row.child(div().flex_none().pt(px(2.0)).child(mark)).child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .flex_col()
                        .items_start()
                        .gap(px(7.0))
                        .child(words)
                        .children(button),
                ),
            )
        };
        let drawn = drawn.flex_none().border_t_1().border_color(colors.line);
        Some(Appear::new(note.id(), drawn).into_any_element())
    }

    /// The note at the right end of the strip that stands there for a hidden sidebar.
    pub(super) fn note_in_strip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let colors = cx.theme().colors;
        let note = self.content.note.as_ref()?;
        let words = div()
            .flex()
            .min_w_0()
            .items_center()
            .gap(px(SIDE))
            .text_body()
            .text_color(colors.soft)
            .child(Mark::new(MarkKind::Look).size(MARK))
            .child(div().min_w_0().truncate().child(note.words.clone()));
        let words = if note.pressed {
            pressable("sidebar-note", cx)
                .min_w_0()
                .rounded(px(CORNER_CONTROL))
                .occlude()
                .cursor_pointer()
                .hover(|style| style.text_color(colors.ink))
                .on_click(cx.listener(|_, _, _, cx| cx.emit(SidebarEvent::NotePressed)))
                .child(words)
                .into_any_element()
        } else {
            words.into_any_element()
        };
        let drawn = div()
            .flex()
            .min_w_0()
            .items_center()
            .gap(px(SIDE))
            .child(words)
            .children(self.note_button(note, cx));
        Some(Appear::new(note.id(), drawn).into_any_element())
    }
}
