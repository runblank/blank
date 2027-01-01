use gpui::{
    AnyElement, App, ClickEvent, Div, FontWeight, IntoElement, SharedString, Stateful, Window, div,
    prelude::*,
};

use super::{brush::Brush, colors};

/// How high a sheet can be.
const HIGHEST: f32 = 388.8;

/// What slides up from below when a person taps a button of a message: a title, and parts
/// under it that scroll when there are many.
pub(super) struct Sheet {
    brush: Brush,
    title: SharedString,
    parts: Vec<AnyElement>,
}

impl Sheet {
    pub(super) fn new(title: impl Into<SharedString>, brush: &Brush) -> Self {
        Self {
            brush: brush.clone(),
            title: title.into(),
            parts: Vec::new(),
        }
    }

    /// A part under the ones it already has.
    pub(super) fn part(mut self, part: impl IntoElement) -> Self {
        self.parts.push(part.into_any_element());
        self
    }

    fn close(&self) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let touched = self.brush.touched.clone();
        move |_, _, cx| touched.update(cx, |touched, cx| touched.close(cx))
    }

    /// A part that closes the sheet when it is tapped.
    fn closing(&self, id: &'static str, part: Div) -> Stateful<Div> {
        part.id(id).cursor_pointer().on_click(self.close())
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
            .child(
                div()
                    .flex_none()
                    .py(zoom.px(12.0))
                    .text_center()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.title.clone()),
            )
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
        // Nothing on it can be chosen, so a tap anywhere closes it.
        let paper = self.closing("sheet", paper);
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
