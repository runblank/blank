use blank_whatsapp::{FileRef, Flow, FlowPart, FlowPartKind, FlowScreen};
use gpui::{AnyElement, App, Div, FontWeight, HighlightStyle, StyledText, div, prelude::*};

use super::{brush::Brush, bubble::button, colors, phone::icon, sheet::green_button};
use crate::icons;

impl Brush {
    /// Goes to a screen of the flow, or back to the chat.
    fn go_to(&self, screen: Option<usize>, cx: &mut App) {
        self.touched.update(cx, |touched, cx| {
            touched.screen = screen;
            cx.notify();
        });
    }

    /// The button under a message that opens the flow.
    pub(super) fn flow_button(&self, words: &str) -> AnyElement {
        let button = button(Some(icons::FILE_TEXT), words, self.zoom);
        if self.flow.is_none() {
            return button.into_any_element();
        }
        let brush = self.clone();
        let id = format!("opens-flow-{}", self.message);
        self.taps(id, button, move |_, cx| {
            brush.go_to(Some(0), cx);
        })
        .into_any_element()
    }
}

/// A screen of a flow, over the chat.
pub(super) fn flow_screen(flow: &Flow, at: usize, brush: &Brush) -> Option<AnyElement> {
    let zoom = brush.zoom;
    let screen = flow.screens.get(at)?;
    let parts: Vec<AnyElement> = screen.parts.iter().map(|one| part(one, brush)).collect();
    let panel = div()
        .absolute()
        .top(zoom.px(46.0))
        .bottom_0()
        .left_0()
        .right_0()
        .flex()
        .flex_col()
        .rounded_t(zoom.px(14.0))
        .rounded_b(zoom.px(31.0))
        .bg(colors::paper())
        .child(head(screen, brush))
        .child(
            div()
                .id(("flow-screen", at))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(zoom.px(14.0))
                .pt(zoom.px(4.0))
                .px(zoom.px(14.0))
                .pb(zoom.px(10.0))
                .children(parts),
        )
        .child(foot(flow, at, brush));
    Some(
        div()
            .absolute()
            .inset_0()
            .rounded(zoom.px(31.0))
            .bg(colors::dim())
            .occlude()
            .child(panel)
            .into_any_element(),
    )
}

/// The title of a screen, with the cross that closes the flow.
fn head(screen: &FlowScreen, brush: &Brush) -> Div {
    let zoom = brush.zoom;
    let closes = brush.clone();
    let cross = div().child(icon(icons::X, 18.0, colors::icon(), zoom));
    let title = if screen.title.is_empty() {
        "Screen title"
    } else {
        &screen.title
    };
    div()
        .flex_none()
        .flex()
        .items_center()
        .h(zoom.px(46.0))
        .px(zoom.px(12.0))
        .child(brush.taps("flow-cross", cross, move |_, cx| {
            closes.go_to(None, cx);
        }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .mr(zoom.px(18.0))
                .truncate()
                .text_center()
                .text_size(zoom.px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.to_owned()),
        )
}

/// The button of a screen, which waits for the answers the screen needs, and who asks.
fn foot(flow: &Flow, at: usize, brush: &Brush) -> Div {
    let zoom = brush.zoom;
    let Some(screen) = flow.screens.get(at) else {
        return div();
    };
    let words = if screen.button.is_empty() {
        "Continue"
    } else {
        &screen.button
    };
    let last = at + 1 >= flow.screens.len();
    let goes = brush.clone();
    let button = green_button(words.to_owned(), zoom);
    let button = brush.taps("flow-button", button, move |_, cx| {
        goes.go_to((!last).then_some(at + 1), cx);
    });
    let by = format!("Managed by {}. ", brush.business);
    let more = by.len()..by.len() + "Learn more".len();
    div()
        .flex_none()
        .pt(zoom.px(8.0))
        .px(zoom.px(14.0))
        .pb(zoom.px(12.0))
        .child(button)
        .child(
            div()
                .mt(zoom.px(7.0))
                .text_center()
                .text_size(zoom.px(11.0))
                .line_height(zoom.px(14.0))
                .text_color(colors::soft())
                .child(
                    StyledText::new(format!("{by}Learn more")).with_highlights([(
                        more,
                        HighlightStyle {
                            color: Some(colors::go()),
                            font_weight: Some(FontWeight::MEDIUM),
                            ..HighlightStyle::default()
                        },
                    )]),
                ),
        )
}

/// One part of a screen.
fn part(part: &FlowPart, brush: &Brush) -> AnyElement {
    let zoom = brush.zoom;
    let or = |instead: &'static str| {
        if part.ask.is_empty() {
            instead.to_owned()
        } else {
            part.ask.clone()
        }
    };
    let text = |words: String, size: f32, line: f32| {
        div()
            .text_size(zoom.px(size))
            .line_height(zoom.px(line))
            .child(words)
    };
    let drawn = match part.kind {
        FlowPartKind::LargeHeading => {
            text(or("Large heading"), 18.0, 23.0).font_weight(FontWeight::SEMIBOLD)
        }
        FlowPartKind::SmallHeading => {
            text(or("Small heading"), 15.0, 20.0).font_weight(FontWeight::SEMIBOLD)
        }
        FlowPartKind::Body => text(or("Body"), 13.0, 18.0),
        FlowPartKind::Caption => text(or("Caption"), 11.5, 15.0).text_color(colors::soft()),
        FlowPartKind::Image => picture(&part.ask, brush),
        _ => return div().into_any_element(),
    };
    div().flex_none().child(drawn).into_any_element()
}

fn picture(path: &str, brush: &Brush) -> Div {
    let zoom = brush.zoom;
    let file = FileRef {
        path: (!path.is_empty()).then(|| path.to_owned()),
        ..FileRef::default()
    };
    let high = match brush.source(Some(&file)) {
        Some(_) => 120.0,
        None => 110.0,
    };
    brush
        .picture(Some(&file), (8.0, 8.0), 16.0)
        .h(zoom.px(high))
}
