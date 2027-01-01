//! What stands on the open screen: its parts one under the other.

use blank_theme::ActiveTheme;
use blank_ui::sizes::CORNER_CONTROL;
use blank_whatsapp::FlowPart;
use gpui::{App, Div, FontWeight, div, prelude::*, px};

use super::{FlowForm, add::kind_name, words::of_part};

/// How high a closed part is, the room before it, and the room for what kind it is.
const HEAD: f32 = 36.0;
const HANDLE: (f32, f32) = (28.0, 34.0);
const KIND_WIDTH: f32 = 98.0;

impl FlowForm {
    pub(super) fn part_of(&self, screen: usize, place: usize) -> Option<&FlowPart> {
        self.flow.screens.get(screen)?.parts.get(place)
    }

    /// How many parts the open screen has.
    pub(super) fn part_count(&self) -> usize {
        let open = self.flow.screens.get(self.screen);
        open.map_or(0, |screen| screen.parts.len())
    }

    /// All parts of the open screen.
    pub(super) fn parts(&self, cx: &App) -> Div {
        let blocks: Vec<Div> = (0..self.part_count())
            .filter_map(|place| self.part_block(place, cx))
            .collect();
        div().flex().flex_col().items_start().children(blocks)
    }

    fn part_block(&self, place: usize, cx: &App) -> Option<Div> {
        let screen = self.screen;
        let part = self.part_of(screen, place)?.clone();
        let colors = cx.theme().colors;
        let at = of_part(screen, place, "");
        let mut warned = self.warned.iter().filter_map(|one| one.at.as_ref());
        let line = match (
            self.mistakes.is_bad_in(&at),
            warned.any(|warned| warned.starts_with(&at)),
        ) {
            (true, _) => colors.bad,
            (false, true) => colors.note_line,
            (false, false) => colors.edge,
        };
        let block = div()
            .flex_none()
            .w_full()
            .mb(px(8.0))
            .rounded(px(CORNER_CONTROL))
            .border_1()
            .border_color(line)
            .bg(colors.field)
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(HEAD))
                    .child(div().flex_none().w(px(HANDLE.0)))
                    .child(self.head(&part, cx)),
            );
        Some(block)
    }

    /// What kind it is and what it says.
    fn head(&self, part: &FlowPart, cx: &App) -> Div {
        let colors = cx.theme().colors;
        div()
            .flex()
            .flex_1()
            .items_center()
            .gap(px(12.0))
            .h(px(HANDLE.1))
            .min_w_0()
            .pr(px(11.0))
            .child(
                div()
                    .flex_none()
                    .w(px(KIND_WIDTH))
                    .text_color(colors.soft)
                    .child(kind_name(part.kind)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(part.ask.replace('\n', " ")),
            )
    }
}
