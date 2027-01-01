//! What stands on the open screen: its parts one under the other. Each can be opened.

use blank_theme::ActiveTheme;
use blank_ui::{icons, sizes::CORNER_CONTROL};
use blank_whatsapp::FlowPart;
use gpui::{Context, Div, FontWeight, Stateful, Window, div, prelude::*, px, svg};

use super::{FlowForm, add::kind_name, words::of_part};

/// How high a closed part is, the room before it, and the room for what kind it is.
const HEAD: f32 = 36.0;
const HANDLE: (f32, f32) = (28.0, 34.0);
const KIND_WIDTH: f32 = 98.0;
/// How wide the words get that say where the answer goes.
const WIDEST_COLUMN: f32 = 210.0;

impl FlowForm {
    pub(super) fn part_of(&self, screen: usize, place: usize) -> Option<&FlowPart> {
        self.flow.screens.get(screen)?.parts.get(place)
    }

    pub(super) fn part_mut(&mut self, screen: usize, place: usize) -> Option<&mut FlowPart> {
        self.flow.screens.get_mut(screen)?.parts.get_mut(place)
    }

    /// How many parts the open screen has.
    pub(super) fn part_count(&self) -> usize {
        let open = self.flow.screens.get(self.screen);
        open.map_or(0, |screen| screen.parts.len())
    }

    /// All parts of the open screen, and the button that adds one.
    pub(super) fn parts(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let blocks: Vec<Div> = (0..self.part_count())
            .filter_map(|place| self.part_block(place, window, cx))
            .collect();
        let add = self.add_button(window, cx);
        div()
            .flex()
            .flex_col()
            .items_start()
            .children(blocks)
            .child(add)
    }

    fn part_block(
        &mut self,
        place: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let screen = self.screen;
        let part = self.part_of(screen, place)?.clone();
        let open = self.part == Some(place);
        let body = open.then(|| self.part_body((screen, place), &part, window, cx));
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
                    .child(self.head(place, &part, open, cx)),
            )
            .children(body);
        Some(block)
    }

    /// What kind it is, what it says and where the answer goes. A click opens or closes it.
    fn head(
        &self,
        place: usize,
        part: &FlowPart,
        open: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let goes_to = part.kind.rule().asks.then(|| self.goes_to(part)).flatten();
        let arrow = match open {
            true => icons::CHEVRON_UP,
            false => icons::CHEVRON_DOWN,
        };
        div()
            .id(("part-head", place))
            .flex()
            .flex_1()
            .items_center()
            .gap(px(12.0))
            .h(px(HANDLE.1))
            .min_w_0()
            .pr(px(11.0))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.part = (this.part != Some(place)).then_some(place);
                cx.notify();
            }))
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
            .children(goes_to.map(|words| {
                div()
                    .flex_none()
                    .max_w(px(WIDEST_COLUMN))
                    .truncate()
                    .text_color(colors.soft)
                    .child(words)
            }))
            .child(
                svg()
                    .data(arrow)
                    .flex_none()
                    .size(px(14.0))
                    .text_color(colors.soft),
            )
    }

    pub(super) fn remove_part(&mut self, place: usize, cx: &mut Context<Self>) {
        if let Some(screen) = self.flow.screens.get_mut(self.screen)
            && place < screen.parts.len()
        {
            screen.parts.remove(place);
            self.part = None;
            self.parts_moved(cx);
        }
    }

    /// Other parts stand in the places now.
    fn parts_moved(&mut self, cx: &mut Context<Self>) {
        self.mistakes
            .forget(&format!("screens.{}.parts.", self.screen));
        self.forget_parts();
        self.changed(cx);
    }
}
