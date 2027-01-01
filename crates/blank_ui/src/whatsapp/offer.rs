use blank_whatsapp::FileRef;
use gpui::{AnyElement, Div, FontWeight, SharedString, div, prelude::*};

use super::{
    Formatted,
    brush::Brush,
    bubble::{Bubble, button, words},
    colors,
    phone::letters,
    sheet::Sheet,
};
use crate::icons;

/// An offer with everything Meta may add to it or change in it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChangedOffer {
    pub picture: Option<FileRef>,
    /// What stands on the picture. Empty when nothing does.
    pub tag: String,
    pub headline: String,
    pub text: String,
    /// Words that stand under the text in the place of an address.
    pub link: String,
    /// The title and the website of what opens from it.
    pub opens: Option<(String, String)>,
    pub button: String,
}

/// The form in which a person signs up for the offers of the business.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SignUp {
    pub text: String,
    /// The business's website. Empty when none is shown.
    pub website: String,
}

pub(super) fn changed_offer(offer: &ChangedOffer, brush: &Brush) -> AnyElement {
    let zoom = brush.zoom;
    let picture =
        brush
            .top_picture(offer.picture.as_ref())
            .when(!offer.tag.is_empty(), |picture| {
                picture.child(
                    div()
                        .absolute()
                        .left(zoom.px(6.0))
                        .top(zoom.px(6.0))
                        .py(zoom.px(2.0))
                        .px(zoom.px(8.0))
                        .rounded(zoom.px(10.0))
                        .bg(colors::go())
                        .text_color(colors::paper())
                        .text_size(zoom.px(12.0))
                        .line_height(zoom.px(17.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(offer.tag.clone()),
                )
            });
    let text = Formatted::new(&offer.text).ending_in(&offer.link);
    let bubble = Bubble::new(zoom)
        .wide()
        .part(picture)
        .title(&offer.headline)
        .text(&text);
    let bubble = match &offer.opens {
        Some((title, website)) => bubble.part(
            div()
                .mt(zoom.px(6.0))
                .mx(zoom.px(5.0))
                .mb(zoom.px(2.0))
                .py(zoom.px(7.0))
                .px(zoom.px(9.0))
                .rounded(zoom.px(6.0))
                .bg(colors::box_fill())
                .child(
                    div()
                        .text_size(zoom.px(13.0))
                        .line_height(zoom.px(17.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title.clone()),
                )
                .child(
                    div()
                        .text_size(zoom.px(12.0))
                        .line_height(zoom.px(16.0))
                        .text_color(colors::soft())
                        .child(website.clone()),
                ),
        ),
        None => bubble,
    };
    bubble
        .button(button(Some(icons::EXTERNAL_LINK), &offer.button, zoom))
        .draw()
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
