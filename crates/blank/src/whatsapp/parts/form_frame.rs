//! What all fields of a form share: their frame, their counter and what they tell.

use std::time::Duration;

use blank_theme::ActiveTheme;
use blank_ui::{TextStyles, sizes::CORNER_CONTROL};
use gpui::{App, BoxShadow, Div, div, prelude::*, px};

/// How long after the last letter a mistake may be shown.
pub const TYPING_PAUSE: Duration = Duration::from_millis(700);

/// What a field of a form tells its owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormFieldEvent {
    /// The text changed.
    Changed,
    /// Nothing was typed for a moment.
    Paused,
    /// The field was left.
    Left,
    /// "Add variable" was clicked. Put one in with `insert`.
    VariableWanted,
    /// The cross in the field was clicked, which takes the field away.
    Removed,
}

/// How a field stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FieldLook {
    /// Something in it stops the form.
    pub bad: bool,
    /// It is shown, but can't be changed.
    pub disabled: bool,
}

/// The frame of a field: red when it is bad, with a ring while it is `held`.
pub fn form_frame(look: FieldLook, held: bool, cx: &App) -> Div {
    let colors = cx.theme().colors;
    let line = match (look.bad, held) {
        (true, _) => colors.bad,
        (false, true) => colors.focus,
        (false, false) => colors.edge,
    };
    let ring = if look.bad {
        colors.bad_fill
    } else {
        colors.halo
    };
    let (ink, fill) = match look.disabled {
        true => (colors.soft, colors.shut),
        false => (colors.ink, colors.field),
    };
    div()
        .flex()
        .items_center()
        .w_full()
        .min_w_0()
        .rounded(px(CORNER_CONTROL))
        .border_1()
        .border_color(line)
        .bg(fill)
        .text_body()
        .text_color(ink)
        .when(held, |this| {
            this.shadow(vec![
                BoxShadow::new(px(0.0), px(0.0), ring).spread_radius(px(3.0)),
            ])
        })
}

/// How much of what fits is used: `14/512`. An emoji counts as two, as on the web.
pub fn form_count(text: &str, max: usize, cx: &App) -> Div {
    div()
        .flex_none()
        .text_size(px(11.0))
        .line_height(px(16.0))
        .text_color(cx.theme().colors.hint)
        .child(format!("{}/{max}", text.encode_utf16().count()))
}
