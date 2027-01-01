use gpui::{AnyElement, BoxShadow, Div, FontWeight, IntoElement, div, prelude::*, px, svg};

use super::{Formatted, Zoom, colors};

/// The width of a message that fills the chat.
const WIDE: f32 = 232.0;

/// The weight of bold words in a message.
const BOLD: FontWeight = FontWeight(650.0);

/// The small corner that points from a message to who wrote it.
const TAIL: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="10" viewBox="0 0 8 10"><path d="M0 0H8V10Z"/></svg>"#;

/// One message as it came in: its parts from top to bottom, and the time.
pub(super) struct Bubble {
    zoom: Zoom,
    parts: Vec<AnyElement>,
}

impl Bubble {
    pub(super) fn new(zoom: Zoom) -> Self {
        Self {
            zoom,
            parts: Vec::new(),
        }
    }

    /// A part under the ones it already has.
    pub(super) fn part(mut self, part: impl IntoElement) -> Self {
        self.parts.push(part.into_any_element());
        self
    }

    /// The words of a message, with an empty line where there are none yet.
    pub(super) fn text(self, text: &Formatted) -> Self {
        let zoom = self.zoom;
        self.part(
            div()
                .pt(zoom.px(7.0))
                .child(words(text, zoom))
                .child(unbroken(text, zoom)),
        )
    }

    pub(super) fn draw(self) -> AnyElement {
        let zoom = self.zoom;
        div()
            .relative()
            .flex_none()
            .flex()
            .flex_col()
            .ml(zoom.px(6.0))
            .min_w(zoom.px(120.0))
            .max_w(zoom.px(WIDE))
            .rounded_tr(zoom.px(9.0))
            .rounded_b(zoom.px(9.0))
            .bg(colors::paper())
            .shadow(vec![
                BoxShadow::new(px(0.0), zoom.px(1.0), colors::shade()).blur_radius(zoom.px(1.0)),
            ])
            .text_size(zoom.px(13.5))
            .line_height(zoom.px(18.5))
            .child(
                svg()
                    .data(TAIL)
                    .absolute()
                    .top_0()
                    .left(zoom.px(-7.0))
                    .w(zoom.px(8.0))
                    .h(zoom.px(10.0))
                    .text_color(colors::paper()),
            )
            .children(self.parts)
            .child(time(zoom))
            .into_any_element()
    }
}

/// The words of a message.
pub(super) fn words(text: &Formatted, zoom: Zoom) -> Div {
    let words = div().px(zoom.px(9.0));
    if text.text().is_empty() {
        words.child("\u{a0}")
    } else {
        words.child(text.styled(BOLD, colors::link()))
    }
}

/// The words without their line breaks, taking width and no height. A message whose words go
/// over several lines gets its full width from it, and not only that of its longest line.
fn unbroken(text: &Formatted, zoom: Zoom) -> Div {
    div()
        .h_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .child(words(text, zoom))
}

/// When the message came.
fn time(zoom: Zoom) -> Div {
    div()
        .pt(zoom.px(1.0))
        .px(zoom.px(9.0))
        .pb(zoom.px(5.0))
        .text_right()
        .text_size(zoom.px(10.5))
        .line_height(zoom.px(14.0))
        .text_color(colors::soft())
        .child("11:59")
}
