use blank_whatsapp::FileRef;
use gpui::{AnyElement, Div, FontWeight, Hsla, ObjectFit, SharedString, div, img, prelude::*};

use super::{
    Zoom,
    brush::Brush,
    colors,
    phone::{icon, letters},
};
use crate::icons;

/// What the phone shows in the place of a chat.
#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    /// The business, as a person sees it who taps on its name.
    Profile(Profile),
}

/// What stands on the page of a business, beside its name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Profile {
    /// Its picture. Its letters stand there while it has none.
    pub photo: Option<FileRef>,
    /// Its username without the @. Empty when it has none.
    pub username: String,
    pub number: String,
    pub description: String,
    pub category: String,
    pub address: String,
    pub email: String,
    pub websites: Vec<String>,
    pub about: String,
}

/// The screen under the status bar that shows `page`.
pub(super) fn page(page: &Page, name: &str, round: &SharedString, brush: &Brush) -> AnyElement {
    let drawn = match page {
        Page::Profile(profile) => profile_page(profile, name, round, brush),
    };
    drawn
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .into_any_element()
}

/// The arrow back, and the title of a page that has one.
fn head(title: Option<&'static str>, brush: &Brush) -> Div {
    let zoom = brush.zoom;
    let (high, aside) = if title.is_some() {
        (42.0, 10.0)
    } else {
        (34.0, 6.0)
    };
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(zoom.px(8.0))
        .h(zoom.px(high))
        .px(zoom.px(aside))
        .bg(colors::paper())
        .text_size(zoom.px(15.0))
        .font_weight(FontWeight::SEMIBOLD)
        .child(icon(icons::CHEVRON_LEFT, 18.0, colors::head_icon(), zoom))
        .children(title)
}

/// A page on `ground`, which also fills the round corners at the bottom of the screen.
fn sheet(ground: Hsla, zoom: Zoom) -> Div {
    div().rounded_b(zoom.px(31.0)).bg(ground)
}

/// What is left free under a page that scrolls, so it doesn't reach over the round corners.
fn corners(zoom: Zoom) -> Div {
    div().flex_none().h(zoom.px(9.0))
}

/// The part of a page that scrolls.
fn body(parts: impl IntoIterator<Item = Div>) -> impl IntoElement {
    div()
        .id("page")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .bg(colors::box_fill())
        .children(parts.into_iter().map(|part| part.flex_none()))
}

/// Some lines that belong together, on white.
fn section(zoom: Zoom) -> Div {
    div()
        .mt(zoom.px(7.0))
        .py(zoom.px(10.0))
        .px(zoom.px(14.0))
        .bg(colors::paper())
        .text_size(zoom.px(12.0))
        .line_height(zoom.px(17.0))
}

/// A line of a section, and nothing when it has no words.
fn line(words: &str, zoom: Zoom) -> Option<Div> {
    (!words.is_empty()).then(|| div().py(zoom.px(4.0)).child(words.to_owned()))
}

/// A line of a section with an icon before its words.
fn row(drawing: &'static [u8], words: &str, zoom: Zoom) -> Option<Div> {
    (!words.trim().is_empty()).then(|| {
        div()
            .flex()
            .gap(zoom.px(10.0))
            .py(zoom.px(4.0))
            .child(icon(drawing, 15.0, colors::icon(), zoom).mt(zoom.px(1.0)))
            .child(div().min_w_0().child(words.to_owned()))
    })
}

fn profile_page(profile: &Profile, name: &str, round: &SharedString, brush: &Brush) -> Div {
    let zoom = brush.zoom;
    let picture = match brush.source(profile.photo.as_ref()) {
        Some(source) => div().flex_none().size(zoom.px(76.0)).child(
            img(source)
                .size_full()
                .object_fit(ObjectFit::Cover)
                .rounded_full(),
        ),
        None => letters(round.clone(), 76.0, 24.0, zoom),
    };
    let name = if name.is_empty() { "Name" } else { name };
    let small = |words: String| {
        div()
            .mt(zoom.px(2.0))
            .text_size(zoom.px(12.0))
            .text_color(colors::soft())
            .child(words)
    };
    let top = div()
        .flex()
        .flex_col()
        .items_center()
        .px(zoom.px(14.0))
        .pb(zoom.px(12.0))
        .bg(colors::paper())
        .text_center()
        .child(picture)
        .child(
            div()
                .flex()
                .items_center()
                .max_w_full()
                .mt(zoom.px(8.0))
                .text_size(zoom.px(16.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(div().min_w_0().child(name.to_owned())),
        )
        .when(!profile.username.is_empty(), |top| {
            top.child(small(format!("@{}", profile.username)))
        })
        .child(small(profile.number.clone()))
        .child(
            div()
                .flex()
                .gap(zoom.px(8.0))
                .w_full()
                .mt(zoom.px(11.0))
                .child(way(icons::PHONE, "Call", zoom))
                .child(way(icons::SEARCH, "Search", zoom)),
        );
    let about = section(zoom)
        .children(line(&profile.description, zoom))
        .children(row(icons::TAG, &profile.category, zoom))
        .children(row(icons::MAP_PIN, &profile.address, zoom))
        .children(row(icons::MAIL, &profile.email, zoom))
        .children(
            profile
                .websites
                .iter()
                .filter_map(|site| row(icons::GLOBE, site, zoom)),
        );
    let more = line(profile.about.trim(), zoom).map(|about| section(zoom).child(about));
    sheet(colors::box_fill(), zoom)
        .child(head(None, brush))
        .child(body([top, about].into_iter().chain(more)))
        .child(corners(zoom))
}

/// One of the two ways on from a profile.
fn way(drawing: &[u8], words: &'static str, zoom: Zoom) -> Div {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .items_center()
        .gap(zoom.px(3.0))
        .pt(zoom.px(7.0))
        .pb(zoom.px(6.0))
        .border(zoom.px(1.0))
        .border_color(colors::way_line())
        .rounded(zoom.px(10.0))
        .text_size(zoom.px(11.5))
        .child(icon(drawing, 16.0, colors::way(), zoom))
        .child(words)
}
