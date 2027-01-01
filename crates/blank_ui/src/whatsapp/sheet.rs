use gpui::{
    AnyElement, App, ClickEvent, Div, ElementId, FontWeight, IntoElement, SharedString, Stateful,
    Window, div, prelude::*,
};

use super::{Zoom, brush::Brush, colors, phone::icon};
use crate::icons;

/// How high a sheet can be.
const HIGHEST: f32 = 388.8;

/// What slides up from below when a person taps a button of a message: a title with a cross,
/// and parts under it that scroll when there are many.
pub(super) struct Sheet {
    brush: Brush,
    title: SharedString,
    parts: Vec<AnyElement>,
    /// A tap anywhere on it closes it, because nothing on it can be chosen.
    only_shows: bool,
}

impl Sheet {
    pub(super) fn new(title: impl Into<SharedString>, brush: &Brush) -> Self {
        Self {
            brush: brush.clone(),
            title: title.into(),
            parts: Vec::new(),
            only_shows: false,
        }
    }

    /// Lets a tap anywhere on it close it.
    pub(super) fn only_shows(mut self) -> Self {
        self.only_shows = true;
        self
    }

    /// A part under the ones it already has.
    pub(super) fn part(mut self, part: impl IntoElement) -> Self {
        self.parts.push(part.into_any_element());
        self
    }

    /// A title over some of the rows, when there is one.
    pub(super) fn heading(self, words: &str) -> Self {
        if words.is_empty() {
            return self;
        }
        let zoom = self.brush.zoom;
        self.part(
            div()
                .flex_none()
                .pt(zoom.px(10.0))
                .px(zoom.px(16.0))
                .pb(zoom.px(2.0))
                .text_size(zoom.px(12.5))
                .line_height(zoom.px(16.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors::go())
                .child(words.to_owned()),
        )
    }

    /// A row of one line, with an icon before its words.
    pub(super) fn line(self, drawing: Option<&[u8]>, words: &str) -> Self {
        let zoom = self.brush.zoom;
        self.part(line(
            drawing.map(|drawing| icon(drawing, 16.0, colors::icon(), zoom)),
            words,
            zoom,
        ))
    }

    /// The green button at the end, which closes the sheet.
    pub(super) fn button(self, words: impl Into<SharedString>, above: f32) -> Self {
        let zoom = self.brush.zoom;
        let button = self
            .closing("sheet-button", green_button(words, zoom))
            .flex_none()
            .mt(zoom.px(above))
            .mx(zoom.px(14.0));
        self.part(button)
    }

    fn close(&self) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let touched = self.brush.touched.clone();
        move |_, _, cx| touched.update(cx, |touched, cx| touched.close(cx))
    }

    /// A part that closes the sheet when it is tapped.
    fn closing(&self, id: impl Into<ElementId>, part: Div) -> Stateful<Div> {
        part.id(id).cursor_pointer().on_click(self.close())
    }

    /// The title between the cross and an equal room at the right.
    fn head(&self) -> Div {
        let zoom = self.brush.zoom;
        let cross = icon(icons::X, 18.0, colors::icon(), zoom);
        div()
            .flex_none()
            .flex()
            .items_center()
            .h(zoom.px(44.0))
            .px(zoom.px(14.0))
            .child(self.closing("sheet-cross", div()).child(cross))
            .child(
                div()
                    .flex_1()
                    .mr(zoom.px(18.0))
                    .text_center()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.title.clone()),
            )
    }

    /// The sheet over the dimmed chat. A tap beside it closes it.
    pub(super) fn draw(mut self) -> AnyElement {
        let zoom = self.brush.zoom;
        let parts = std::mem::take(&mut self.parts);
        let rows = div()
            .id("sheet-rows")
            .flex()
            .flex_col()
            .min_h_0()
            .overflow_y_scroll()
            .child(self.head())
            .children(parts)
            .child(div().flex_none().h(zoom.px(10.0)));
        let paper = div()
            .flex()
            .flex_col()
            .max_h(zoom.px(HIGHEST))
            .pt(zoom.px(6.0))
            .pb(zoom.px(10.0))
            .rounded_t(zoom.px(16.0))
            .rounded_b(zoom.px(31.0))
            .bg(colors::paper())
            .child(rows);
        let paper = if self.only_shows {
            self.closing("sheet", paper)
        } else {
            paper.id("sheet")
        };
        div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .justify_end()
            .rounded(zoom.px(31.0))
            .bg(colors::dim())
            .occlude()
            .child(div().id("sheet-beside").flex_1().on_click(self.close()))
            .child(paper)
            .into_any_element()
    }
}

/// A row of one line with something small before its words.
pub(super) fn line(before: Option<impl IntoElement>, words: &str, zoom: Zoom) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(zoom.px(12.0))
        .h(zoom.px(40.0))
        .px(zoom.px(16.0))
        .text_size(zoom.px(13.5))
        .children(before)
        .child(div().min_w_0().child(words.to_owned()))
}

/// The ring beside something that can be chosen.
pub(super) fn ring(zoom: Zoom) -> Div {
    div()
        .flex_none()
        .size(zoom.px(17.0))
        .rounded_full()
        .border(zoom.px(1.5))
        .border_color(colors::ring())
}

/// The round green button at the end of a sheet or of a screen.
pub(super) fn green_button(words: impl Into<SharedString>, zoom: Zoom) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .h(zoom.px(36.0))
        .rounded(zoom.px(18.0))
        .bg(colors::go())
        .text_color(colors::paper())
        .text_size(zoom.px(13.5))
        .font_weight(FontWeight::SEMIBOLD)
        .child(words.into())
}
