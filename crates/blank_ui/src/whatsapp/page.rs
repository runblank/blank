use blank_whatsapp::{FileRef, Product};
use gpui::{
    AnyElement, Div, FontWeight, Hsla, ObjectFit, Pixels, SharedString, div, img, prelude::*, svg,
};

use super::{
    Zoom,
    brush::Brush,
    colors,
    phone::{icon, letters},
    sheet::green_button,
};
use crate::icons;

/// The ground of the blue tick, under its check.
const TICK: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="M3.85 8.62a4 4 0 0 1 4.78-4.77 4 4 0 0 1 6.74 0 4 4 0 0 1 4.78 4.78 4 4 0 0 1 0 6.74 4 4 0 0 1-4.77 4.78 4 4 0 0 1-6.75 0 4 4 0 0 1-4.78-4.77 4 4 0 0 1 0-6.76"/></svg>"#;

/// The check in the blue tick.
const CHECK: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="m16 9-5.5 5.5L8 12"/></svg>"#;

/// What the phone shows in the place of a chat.
#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    /// The business, as a person sees it who taps on its name.
    Profile(Profile),
    /// The phone's catalog.
    Catalog {
        /// A person can put products into a cart.
        cart: bool,
        /// The codes of the products that are out of stock.
        sold_out: Vec<String>,
    },
    /// What a business that sells online says about itself.
    Details(Details),
    /// A call to the business that nobody has taken yet.
    Calling,
}

/// What stands on the page of a business, beside its name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Profile {
    /// Its picture. Its letters stand there while it has none.
    pub photo: Option<FileRef>,
    /// It has the blue tick.
    pub tick: bool,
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

/// A business's own words about who it is and how to reach it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Details {
    pub legal_name: String,
    /// The kind of business, such as Private company.
    pub kind: String,
    pub grievance_officer: Reached,
    pub care: Reached,
}

/// How somebody is reached. What is empty isn't shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reached {
    pub name: String,
    pub email: String,
    pub landline: String,
    pub mobile: String,
}

/// The screen under the status bar that shows `page`.
pub(super) fn page(page: &Page, name: &str, round: &SharedString, brush: &Brush) -> AnyElement {
    let drawn = match page {
        Page::Profile(profile) => profile_page(profile, name, round, brush),
        Page::Catalog { cart, sold_out } => catalog_page(*cart, sold_out, round, brush),
        Page::Details(details) => details_page(details, brush),
        Page::Calling => calling(round, brush),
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
                .child(div().min_w_0().child(name.to_owned()))
                .when(profile.tick, |name| name.child(tick(zoom))),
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

/// The blue tick of a business, this large.
pub fn blue_tick(size: Pixels) -> Div {
    let layer = |drawing: &[u8], color| {
        svg()
            .data(drawing)
            .absolute()
            .inset_0()
            .size_full()
            .text_color(color)
    };
    div()
        .relative()
        .flex_none()
        .size(size)
        .child(layer(TICK, colors::tick()))
        .child(layer(CHECK, colors::paper()))
}

/// The same beside the name of the business on its page.
fn tick(zoom: Zoom) -> Div {
    blue_tick(zoom.px(18.0)).ml(zoom.px(5.0))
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

fn catalog_page(cart: bool, sold_out: &[String], round: &SharedString, brush: &Brush) -> Div {
    let zoom = brush.zoom;
    let business = section(zoom)
        .mt_0()
        .flex()
        .items_center()
        .gap(zoom.px(9.0))
        .child(letters(round.clone(), 32.0, 12.0, zoom))
        .child(
            div()
                .min_w_0()
                .text_size(zoom.px(13.5))
                .line_height(zoom.px(20.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(brush.business.clone()),
        );
    let products = brush.catalog.iter().map(|one| {
        let here = !sold_out.contains(&one.code);
        product(one, here, cart, brush)
    });
    let products = section(zoom).children(products);
    let page = sheet(colors::paper(), zoom)
        .child(head(Some("Catalog"), brush))
        .child(body([business, products]));
    if !cart {
        return page.child(corners(zoom));
    }
    page.child(
        div()
            .flex_none()
            .pt(zoom.px(8.0))
            .px(zoom.px(14.0))
            .pb(zoom.px(16.0))
            .border_t(zoom.px(1.0))
            .border_color(colors::row_line())
            .child(green_button("View cart", zoom)),
    )
}

/// A product in the catalog, with a plus that puts it into the cart. It is paler when it
/// isn't `here`.
fn product(product: &Product, here: bool, cart: bool, brush: &Brush) -> Div {
    let zoom = brush.zoom;
    let price = if here {
        brush.price(product.price.as_ref())
    } else {
        "Out of stock".to_owned()
    };
    div()
        .flex()
        .items_center()
        .gap(zoom.px(10.0))
        .py(zoom.px(7.0))
        .border_b(zoom.px(1.0))
        .border_color(colors::row_line())
        .when(!here, |row| row.opacity(0.55))
        .child(brush.small_picture(product.picture.as_ref(), 46.0, 6.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        // The space after the last word of a line may stand outside.
                        .mr(zoom.px(-3.5))
                        .text_size(zoom.px(12.5))
                        .line_height(zoom.px(16.0))
                        .font_weight(FontWeight::MEDIUM)
                        .child(product.name.clone()),
                )
                .when(!product.description.is_empty(), |words| {
                    words.child(
                        div()
                            .max_w(zoom.px(130.0))
                            .truncate()
                            .text_size(zoom.px(11.5))
                            .line_height(zoom.px(15.0))
                            .text_color(colors::soft())
                            .child(product.description.clone()),
                    )
                })
                .child(div().line_height(zoom.px(16.0)).child(price)),
        )
        .when(cart && here, |row| {
            row.child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(zoom.px(24.0))
                    .rounded_full()
                    .bg(colors::call_fill())
                    .child(icon(icons::PLUS, 13.0, colors::go(), zoom)),
            )
        })
}

fn details_page(details: &Details, brush: &Brush) -> Div {
    let zoom = brush.zoom;
    let titled = |title: &str| {
        let title = line(title, zoom).map(|title| title.font_weight(FontWeight::SEMIBOLD));
        section(zoom).children(title)
    };
    let reached = |title: &str, who: &Reached| {
        titled(title)
            .children(row(icons::CONTACT_ROUND, &who.name, zoom))
            .children(row(icons::MAIL, &who.email, zoom))
            .children(row(icons::PHONE, &who.landline, zoom))
            .children(row(icons::PHONE, &who.mobile, zoom))
    };
    let name = if details.legal_name.is_empty() {
        "Legal name"
    } else {
        &details.legal_name
    };
    sheet(colors::box_fill(), zoom)
        .child(head(Some("Business details"), brush))
        .child(body([
            titled(name).children(row(icons::STORE, &details.kind, zoom)),
            reached("Grievance officer", &details.grievance_officer),
            reached("Customer care", &details.care),
        ]))
        .child(corners(zoom))
}

/// The dark screen of a call.
fn calling(round: &SharedString, brush: &Brush) -> Div {
    let zoom = brush.zoom;
    let button = |drawing: &[u8], ground| {
        div()
            .flex()
            .items_center()
            .justify_center()
            .size(zoom.px(52.0))
            .rounded_full()
            .bg(ground)
            .child(icon(drawing, 21.0, colors::paper(), zoom))
    };
    sheet(colors::call_ground(), zoom)
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(zoom.px(6.0))
                .child(letters(round.clone(), 96.0, 30.0, zoom).mb(zoom.px(8.0)))
                .child(
                    div()
                        .text_size(zoom.px(17.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors::paper())
                        .child(brush.business.clone()),
                )
                .child(div().text_color(colors::field_line()).child("Calling")),
        )
        .child(
            div()
                .flex_none()
                .flex()
                .justify_center()
                .gap(zoom.px(28.0))
                .pb(zoom.px(34.0))
                .child(button(icons::MIC, colors::call_button()))
                .child(button(icons::PHONE_OFF, colors::pin())),
        )
}
