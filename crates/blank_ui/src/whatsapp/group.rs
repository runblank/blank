use blank_whatsapp::FileRef;
use gpui::{AnyElement, Div, FontWeight, ObjectFit, SharedString, div, img, prelude::*};

use super::{
    Formatted,
    brush::Brush,
    bubble::{Bubble, button},
    colors,
    phone::icon,
    sheet::green_button,
};
use crate::icons;

/// WhatsApp's words on the button that joins a group.
pub fn join_group(approved: bool) -> &'static str {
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
    bubble
        .button(button(None, join_group(approved), zoom))
        .draw()
}

/// The invite a person sees who opened the link, with what the group is for.
pub(super) fn join_sheet(
    group: &str,
    photo: Option<&FileRef>,
    about: &str,
    approved: bool,
    brush: &Brush,
) -> AnyElement {
    let zoom = brush.zoom;
    let paper = div()
        .flex()
        .flex_col()
        .items_center()
        .gap(zoom.px(3.0))
        .pt(zoom.px(7.0))
        .px(zoom.px(18.0))
        .pb(zoom.px(20.0))
        .rounded_t(zoom.px(16.0))
        .rounded_b(zoom.px(31.0))
        .bg(colors::paper())
        .text_center()
        .child(
            div()
                .w(zoom.px(34.0))
                .h(zoom.px(4.0))
                .mb(zoom.px(10.0))
                .rounded(zoom.px(2.0))
                .bg(colors::grip()),
        )
        .child(round_picture(photo, 60.0, brush).mb(zoom.px(5.0)))
        .child(
            div()
                .text_size(zoom.px(15.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(name(group)),
        )
        .child(
            div()
                .text_size(zoom.px(12.0))
                .text_color(colors::soft())
                .child(format!("Made by {}", brush.business)),
        )
        .when(!about.trim().is_empty(), |paper| {
            paper.child(
                div()
                    .max_h(zoom.px(68.0))
                    .mt(zoom.px(6.0))
                    .overflow_hidden()
                    .text_size(zoom.px(12.5))
                    .line_height(zoom.px(17.0))
                    .text_color(colors::head_icon())
                    .child(about.to_owned()),
            )
        })
        .child(
            green_button(join_group(approved), zoom)
                .w_full()
                .mt(zoom.px(13.0)),
        );
    div()
        .absolute()
        .inset_0()
        .flex()
        .flex_col()
        .justify_end()
        .rounded(zoom.px(31.0))
        .bg(colors::lighter_dim())
        .occlude()
        .child(paper)
        .into_any_element()
}

fn name(group: &str) -> SharedString {
    if group.is_empty() {
        "Name of the group".into()
    } else {
        group.to_owned().into()
    }
}
