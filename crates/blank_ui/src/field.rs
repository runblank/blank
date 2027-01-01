use blank_theme::ActiveTheme;
use gpui::{App, BoxShadow, Div, Pixels, Styled, div, px};

use crate::TextStyles;
use crate::sizes::{CONTROL_HEIGHT, CORNER_CONTROL};

/// Height of a field in a form with sections.
pub(crate) const TALL_HEIGHT: f32 = 30.0;

/// The height of a single-line field.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FieldSize {
    /// A field 28 px high, for a page or a form.
    #[default]
    Regular,
    /// A field 28 px high, for a sheet's field row.
    Compact,
    /// A field 30 px high, for a form with sections.
    Tall,
}

impl FieldSize {
    /// The height of a field of this size.
    pub(crate) fn height(self) -> Pixels {
        match self {
            Self::Regular | Self::Compact => px(CONTROL_HEIGHT),
            Self::Tall => px(TALL_HEIGHT),
        }
    }
}

/// The box a field of the round sits in: radius 6 px, a 1 px edge line, the field
/// background, 9 px left and right, body text in ink, and a focus line with a 3 px halo
/// while it holds the keyboard.
pub(crate) fn field_frame(cx: &App, focused: bool, disabled: bool) -> Div {
    let colors = cx.theme().colors;
    let frame = div()
        .flex()
        .items_center()
        .px(px(9.0))
        .rounded(px(CORNER_CONTROL))
        .border_1()
        .border_color(if focused { colors.focus } else { colors.edge })
        .bg(colors.field)
        .overflow_hidden()
        .text_body()
        .text_color(if disabled { colors.off } else { colors.ink });
    if focused {
        frame.shadow(vec![
            BoxShadow::new(px(0.0), px(0.0), colors.halo).spread_radius(px(3.0)),
        ])
    } else {
        frame
    }
}

/// Registers the key bindings of the round's fields. Call once at start-up.
pub fn bind_field_keys(cx: &mut App) {
    crate::number_field::bind_number_field_keys(cx);
    crate::long_text::bind_long_text_keys(cx);
    crate::date_picker::bind_date_picker_keys(cx);
}
