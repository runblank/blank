use gpui::{AnyElement, BoxShadow, Div, FontWeight, IntoElement, div, prelude::*, px, svg};

use super::{Formatted, Zoom, colors, phone::icon};

/// The width of a message with a picture or with buttons.
pub(super) const WIDE: f32 = 232.0;

/// How far the widest message reaches into the edge of the chat at the right.
const OVER_EDGE: f32 = 4.0;

/// The width of one card among others to slide through.
pub(super) const CARD: f32 = 202.0;

/// The weight of bold words in a message.
const BOLD: FontWeight = FontWeight(650.0);

/// The width of a space in a message.
const SPACE: f32 = 3.8;

/// The small corner that points from a message to who wrote it.
const TAIL: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="10" viewBox="0 0 8 10"><path d="M0 0H8V10Z"/></svg>"#;

/// One message as it came in: its parts from top to bottom, the time, and the buttons.
pub(super) struct Bubble {
    zoom: Zoom,
    wide: bool,
    /// One card among others: narrower, and without a time and a corner that points.
    card: bool,
    /// From the person who holds the phone.
    mine: bool,
    /// Without the time under its words.
    timeless: bool,
    /// How much lower than others it stands.
    lower: f32,
    /// The last part is a title, so the words stand close under it.
    titled: bool,
    parts: Vec<AnyElement>,
    buttons: Vec<AnyElement>,
}

impl Bubble {
    pub(super) fn new(zoom: Zoom) -> Self {
        Self {
            zoom,
            wide: false,
            card: false,
            mine: false,
            timeless: false,
            lower: 0.0,
            titled: false,
            parts: Vec::new(),
            buttons: Vec::new(),
        }
    }

    /// As wide as a message with a picture, however short its words are.
    pub(super) fn wide(mut self) -> Self {
        self.wide = true;
        self
    }

    /// One card among others to slide through.
    pub(super) fn card(mut self) -> Self {
        self.card = true;
        self.timeless = true;
        self
    }

    /// From the person who holds the phone: green, and at the right.
    pub(super) fn mine(mut self) -> Self {
        self.mine = true;
        self
    }

    /// Leaves out the time.
    pub(super) fn timeless(mut self) -> Self {
        self.timeless = true;
        self
    }

    /// Stands `lower` than others, as a message does that starts with a box of its own.
    pub(super) fn lower(mut self, lower: f32) -> Self {
        self.lower = lower;
        self
    }

    /// A part under the ones it already has.
    pub(super) fn part(mut self, part: impl IntoElement) -> Self {
        self.parts.push(part.into_any_element());
        self.titled = false;
        self
    }

    /// A button under the message. It makes the message wide.
    pub(super) fn button(mut self, button: impl IntoElement) -> Self {
        self.buttons.push(button.into_any_element());
        self.wide()
    }

    /// The words of a message, with an empty line where there are none yet.
    pub(super) fn text(self, text: &Formatted) -> Self {
        let zoom = self.zoom;
        let above = if self.titled { 3.0 } else { 7.0 };
        self.part(
            div()
                .pt(zoom.px(above))
                .px(zoom.px(9.0))
                .child(words(text, zoom))
                .child(unbroken(text, zoom)),
        )
    }

    /// The title above the words, when there is one.
    pub(super) fn title(self, text: &str) -> Self {
        if text.is_empty() {
            return self;
        }
        let zoom = self.zoom;
        let mut bubble = self.part(
            div()
                .pt(zoom.px(7.0))
                .px(zoom.px(9.0))
                .text_size(zoom.px(14.0))
                .font_weight(BOLD)
                .child(text.to_owned()),
        );
        bubble.titled = true;
        bubble
    }

    /// The small line under the words, when there is one.
    pub(super) fn footer(self, text: &str) -> Self {
        if text.is_empty() {
            return self;
        }
        let zoom = self.zoom;
        self.part(
            div()
                .pt(zoom.px(3.0))
                .px(zoom.px(9.0))
                .text_size(zoom.px(12.0))
                .line_height(zoom.px(16.0))
                .text_color(colors::soft())
                .child(text.to_owned()),
        )
    }

    pub(super) fn draw(self) -> AnyElement {
        let zoom = self.zoom;
        div()
            .relative()
            .flex_none()
            .flex()
            .flex_col()
            .mt(zoom.px(self.lower))
            .map(|bubble| match (self.card, self.wide) {
                _ if self.mine => bubble.self_end(),
                (true, _) => bubble.w(zoom.px(CARD)),
                (false, true) => bubble.ml(zoom.px(6.0)).w(zoom.px(WIDE)),
                // Without the margin at the right its height would be measured for a narrower
                // message than the one that is drawn.
                (false, false) => bubble
                    .ml(zoom.px(6.0))
                    .mr(zoom.px(-OVER_EDGE))
                    .min_w(zoom.px(120.0))
                    .max_w(zoom.px(WIDE)),
            })
            .rounded_b(zoom.px(9.0))
            .map(|bubble| {
                if self.mine {
                    bubble.rounded_tl(zoom.px(9.0)).bg(colors::mine())
                } else {
                    bubble.rounded_tr(zoom.px(9.0)).bg(colors::paper())
                }
            })
            .shadow(vec![
                BoxShadow::new(px(0.0), zoom.px(1.0), colors::shade()).blur_radius(zoom.px(1.0)),
            ])
            .text_size(zoom.px(13.5))
            .line_height(zoom.px(18.5))
            .when(!self.card && !self.mine, |bubble| {
                bubble.child(
                    svg()
                        .data(TAIL)
                        .absolute()
                        .top_0()
                        .left(zoom.px(-7.0))
                        .w(zoom.px(8.0))
                        .h(zoom.px(10.0))
                        .text_color(colors::paper()),
                )
            })
            .children(self.parts)
            .when(!self.timeless, |bubble| bubble.child(time(zoom)))
            .children(self.buttons)
            .into_any_element()
    }
}

/// The words of a message. The space after the last word of a line may stand outside, so it
/// doesn't push the word to the next line.
pub(super) fn words(text: &Formatted, zoom: Zoom) -> Div {
    let words = div().mr(zoom.px(-SPACE));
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
        .child(words(text, zoom).mr_0())
}

/// A button under a message: an icon, when it has one, and its words.
pub(super) fn button(drawing: Option<&[u8]>, words: &str, zoom: Zoom) -> Div {
    button_row(zoom)
        .children(drawing.map(|drawing| icon(drawing, 15.0, colors::button(), zoom)))
        .child(button_words(words))
}

/// The row of a button under a message, with the line above it.
pub(super) fn button_row(zoom: Zoom) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .gap(zoom.px(7.0))
        .h(zoom.px(38.0))
        .border_t(zoom.px(1.0))
        .border_color(colors::line())
        .text_color(colors::button())
        .font_weight(FontWeight::MEDIUM)
}

/// The words of a button, on one line.
pub(super) fn button_words(words: &str) -> Div {
    let words = if words.is_empty() { "Button" } else { words };
    div().min_w_0().truncate().child(words.to_owned())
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
