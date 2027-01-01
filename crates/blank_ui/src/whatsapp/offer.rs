use gpui::{AnyElement, Div, FontWeight, SharedString, div, prelude::*};

use super::{Formatted, brush::Brush, bubble::words, colors, phone::letters, sheet::Sheet};

/// The form in which a person signs up for the offers of the business.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SignUp {
    pub text: String,
    /// The business's website. Empty when none is shown.
    pub website: String,
}

/// The sheet with the form. A tap on it is the answer and closes it.
pub(super) fn sign_up_sheet(form: &SignUp, round: &SharedString, brush: &Brush) -> AnyElement {
    let zoom = brush.zoom;
    let website = form.website.trim();
    let website = website
        .strip_prefix("https://")
        .or_else(|| website.strip_prefix("http://"))
        .unwrap_or(website);
    let link = |words: &str| div().text_color(colors::link()).child(words.to_owned());
    let about = div()
        .flex_none()
        .flex()
        .flex_col()
        .items_center()
        .pt(zoom.px(14.0))
        .px(zoom.px(20.0))
        .pb(zoom.px(16.0))
        .text_center()
        .text_size(zoom.px(13.5))
        .child(letters(round.clone(), 54.0, 17.0, zoom).mb(zoom.px(8.0)))
        .child(
            div()
                .text_size(zoom.px(15.0))
                .line_height(zoom.px(19.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(brush.business.clone()),
        )
        .child(
            div()
                .w_full()
                .pt(zoom.px(6.0))
                .pb(zoom.px(10.0))
                .line_height(zoom.px(18.0))
                .text_color(colors::head_icon())
                .child(words(&Formatted::new(&form.text), zoom)),
        )
        .child(link("Privacy policy"))
        .when(!website.is_empty(), |about| about.child(link(website)));
    Sheet::new("Offers and news", brush)
        .only_shows()
        .part(about)
        .button("Sign up", 12.0)
        .draw()
}

/// The line in the chat of somebody who signed up.
pub(super) fn signed_up(brush: &Brush) -> AnyElement {
    let zoom = brush.zoom;
    let words: Div = div()
        .max_w(zoom.px(215.3))
        .mt(zoom.px(4.0))
        .mb(zoom.px(2.0))
        .py(zoom.px(5.0))
        .px(zoom.px(10.0))
        .rounded(zoom.px(8.0))
        .bg(colors::paper())
        .text_color(colors::icon())
        .text_size(zoom.px(12.0))
        .line_height(zoom.px(16.0))
        .text_center()
        .child(format!("You signed up for offers from {}", brush.business));
    div()
        .flex_none()
        .flex()
        .justify_center()
        .w_full()
        .child(words)
        .into_any_element()
}
