use blank_whatsapp::FileRef;
use gpui::{AnyElement, Div, FontWeight, ObjectFit, SharedString, div, img, prelude::*};

use super::{
    Formatted,
    brush::Brush,
    bubble::{Bubble, button},
    colors,
    phone::icon,
};
use crate::icons;

/// WhatsApp's words on the button that joins a group.
fn join(approved: bool) -> &'static str {
    if approved {
        "Ask to join"
    } else {
        "Join group"
    }
}

/// The picture of a group in a round, `size` across.
fn round_picture(photo: Option<&FileRef>, size: f32, brush: &Brush) -> Div {
    let zoom = brush.zoom;
    let round = div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(zoom.px(size))
        .rounded_full()
        .bg(colors::person_fill());
    match brush.source(photo) {
        Some(source) => round.child(
            img(source)
                .size_full()
                .object_fit(ObjectFit::Cover)
                .rounded_full(),
        ),
        None => {
            let drawing = if size > 40.0 { 26.0 } else { 16.0 };
            round.child(icon(icons::USERS, drawing, colors::soft(), zoom))
        }
    }
}

/// A message with the link to a group. `approved` says that the business lets each one in.
pub(super) fn group_link(
    group: &str,
    photo: Option<&FileRef>,
    text: &str,
    approved: bool,
    brush: &Brush,
) -> AnyElement {
    let zoom = brush.zoom;
    let invite = div()
        .flex()
        .items_center()
        .gap(zoom.px(9.0))
        .mx(zoom.px(4.0))
        .mb(zoom.px(2.0))
        .p(zoom.px(8.0))
        .rounded(zoom.px(7.0))
        .bg(colors::box_fill())
        .child(round_picture(photo, 36.0, brush))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(zoom.px(13.0))
                        .line_height(zoom.px(17.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name(group)),
                )
                .child(
                    div()
                        .text_size(zoom.px(11.5))
                        .line_height(zoom.px(15.0))
                        .text_color(colors::soft())
                        .child("WhatsApp group invite"),
                ),
        );
    let bubble = Bubble::new(zoom).lower(4.0).part(invite);
    let bubble = if text.is_empty() {
        bubble
    } else {
        bubble.text(&Formatted::new(text).with_links())
    };
    bubble.button(button(None, join(approved), zoom)).draw()
}

fn name(group: &str) -> SharedString {
    if group.is_empty() {
        "Name of the group".into()
    } else {
        group.to_owned().into()
    }
}
