//! The choice where a number is used: on the phone too, or only in Blank.

use blank_theme::ActiveTheme;
use blank_ui::{TextStyles, sizes::CORNER_CONTROL};
use gpui::{App, Div, Stateful, div, prelude::*, px};

/// The height of a line of text in a choice.
const LINE: f32 = 20.0;

/// One of the two choices, with the circle that says whether it is taken.
pub(super) fn where_used(on_phone: bool, chosen: bool, cx: &App) -> Stateful<Div> {
    let colors = cx.theme().colors;
    let (id, name, calls) = if on_phone {
        (
            "connect-on-phone",
            "On my phone and in Blank",
            "Calls ring on the phone.",
        )
    } else {
        (
            "connect-only-here",
            "Only in Blank",
            "Calls ring in Blank once Meta has verified your business.",
        )
    };
    let circle = div().flex_none().size(px(15.0)).rounded_full();
    let circle = if chosen {
        circle
            .border(px(4.5))
            .border_color(colors.main)
            .bg(gpui::white())
    } else {
        circle.border_1().border_color(colors.mark)
    };
    div()
        .id(id)
        .flex()
        .items_start()
        .gap(px(11.0))
        .rounded(px(CORNER_CONTROL))
        .bg(colors.field)
        .cursor_pointer()
        // The thicker line of the taken one goes inwards, so that its words stay in place.
        .map(|this| {
            if chosen {
                this.pt(px(8.0))
                    .px(px(11.0))
                    .pb(px(9.0))
                    .border_2()
                    .border_color(colors.main)
            } else {
                this.pt(px(9.0))
                    .px(px(12.0))
                    .pb(px(10.0))
                    .border_1()
                    .border_color(colors.edge)
                    .hover(move |style| style.border_color(colors.edge_over))
            }
        })
        .child(div().flex().items_center().h(px(LINE)).child(circle))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(1.0))
                .child(
                    div()
                        .text_button()
                        .line_height(px(LINE))
                        .text_color(colors.ink)
                        .child(name),
                )
                .child(div().text_color(colors.soft).child(calls)),
        )
}
