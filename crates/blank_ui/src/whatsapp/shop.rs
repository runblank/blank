use blank_whatsapp::{FileRef, Money, Product, ProductSection};
use gpui::{AnyElement, App, Div, FontWeight, div, prelude::*};

use super::{
    Formatted,
    brush::Brush,
    bubble::{Bubble, CARD, WIDE, button},
    cards::cards,
    colors,
    sheet::Sheet,
};
use crate::icons;

/// A picture of a product is this much wider than high.
const WIDER: f32 = 1.5;

/// The width of the phone's screen.
const SCREEN: f32 = 254.0;

impl Brush {
    /// An amount as the screens write it.
    pub(super) fn money(&self, amount: i64, currency: &str) -> String {
        self.words
            .map_or(String::new(), |words| (words.money)(amount, currency))
    }

    pub(super) fn price(&self, price: Option<&Money>) -> String {
        price.map_or(String::new(), |price| {
            self.money(price.amount, &price.currency)
        })
    }

    /// A small square picture of a product.
    pub(super) fn small_picture(&self, file: Option<&FileRef>, size: f32, round: f32) -> Div {
        let zoom = self.zoom;
        self.picture(file, (round, round), 14.0)
            .flex_none()
            .size(zoom.px(size))
            .bg(colors::row_line())
    }

    /// A product's picture over the whole width of what it stands in.
    fn wide_picture(&self, file: Option<&FileRef>, wide: f32, round: f32) -> Div {
        self.picture(file, (round, 0.0), 14.0)
            .flex_none()
            .h(self.zoom.px(wide / WIDER))
    }

    /// The name of a product and its price, under its picture.
    fn name_and_price(&self, product: &Product) -> Div {
        let zoom = self.zoom;
        div()
            .pt(zoom.px(7.0))
            .px(zoom.px(9.0))
            .line_height(zoom.px(17.0))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(product.name.clone()),
            )
            .child(
                div()
                    .text_size(zoom.px(12.5))
                    .text_color(colors::soft())
                    .child(self.price(product.price.as_ref())),
            )
    }

    /// The box at the top of a message about products or an order: a picture, a title and
    /// small lines under it.
    pub(super) fn picture_box(
        &self,
        file: Option<&FileRef>,
        title: String,
        lines: impl IntoIterator<Item = String>,
    ) -> Div {
        let zoom = self.zoom;
        div()
            .flex()
            .items_center()
            .gap(zoom.px(9.0))
            .mx(zoom.px(5.0))
            .mb(zoom.px(6.0))
            .p(zoom.px(7.0))
            .rounded(zoom.px(7.0))
            .bg(colors::box_fill())
            .child(self.small_picture(file, 44.0, 5.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .line_height(zoom.px(17.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .children(lines.into_iter().map(|line| {
                        div()
                            .text_size(zoom.px(12.0))
                            .line_height(zoom.px(16.0))
                            .text_color(colors::soft())
                            .child(line)
                    })),
            )
    }

    /// A row of a sheet with a product: its picture, its name and a small line.
    pub(super) fn product_row(&self, file: Option<&FileRef>, name: &str, line: String) -> Div {
        let zoom = self.zoom;
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(zoom.px(10.0))
            .py(zoom.px(7.0))
            .px(zoom.px(14.0))
            .border_b(zoom.px(1.0))
            .border_color(colors::row_line())
            .child(self.small_picture(file, 40.0, 6.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .line_height(zoom.px(17.0))
                            .font_weight(FontWeight::MEDIUM)
                            .child(name.to_owned()),
                    )
                    .child(
                        div()
                            .text_size(zoom.px(12.0))
                            .line_height(zoom.px(16.0))
                            .text_color(colors::soft())
                            .child(line),
                    ),
            )
    }
}

/// How many things there are.
pub(super) fn items(count: usize) -> String {
    match count {
        1 => "1 item".to_owned(),
        count => format!("{count} items"),
    }
}

/// A message that shows the whole catalog.
pub(super) fn catalog(
    product: Option<&Product>,
    text: &str,
    footer: &str,
    brush: &Brush,
) -> AnyElement {
    let title = format!("View {}'s Catalog on WhatsApp", brush.business);
    let note = "Browse pictures and details of our offerings.".to_owned();
    let picture = product.and_then(|product| product.picture.as_ref());
    Bubble::new(brush.zoom)
        .lower(5.0)
        .part(brush.picture_box(picture, title, [note]))
        .text(&Formatted::new(text))
        .footer(footer)
        .button(brush.opens(0, button(None, "View catalog", brush.zoom)))
        .draw()
}

/// The opened catalog.
pub(super) fn catalog_sheet(brush: &Brush) -> AnyElement {
    rows(Sheet::new("Catalog", brush), &brush.catalog, brush)
        .button("View cart", 12.0)
        .draw()
}

fn rows(sheet: Sheet, products: &[Product], brush: &Brush) -> Sheet {
    products.iter().fold(sheet, |sheet, product| {
        sheet.part(brush.product_row(
            product.picture.as_ref(),
            &product.name,
            brush.price(product.price.as_ref()),
        ))
    })
}

/// A message about one product.
pub(super) fn one_product(
    product: &Product,
    text: &str,
    footer: &str,
    brush: &Brush,
) -> AnyElement {
    Bubble::new(brush.zoom)
        .part(brush.wide_picture(product.picture.as_ref(), WIDE, 7.0))
        .part(brush.name_and_price(product))
        .text(&Formatted::new(text))
        .footer(footer)
        .button(brush.opens(0, button(None, "View", brush.zoom)))
        .draw()
}

/// One product, opened.
pub(super) fn product_sheet(product: &Product, brush: &Brush) -> AnyElement {
    let zoom = brush.zoom;
    let words = div()
        .flex_none()
        .pt(zoom.px(10.0))
        .px(zoom.px(16.0))
        .pb(zoom.px(14.0))
        .child(
            div()
                .text_size(zoom.px(15.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(product.name.clone()),
        )
        .child(brush.price(product.price.as_ref()))
        .child(
            div()
                .mt(zoom.px(3.0))
                .text_size(zoom.px(12.5))
                .text_color(colors::soft())
                .child(product.description.clone()),
        );
    Sheet::new(brush.business.clone(), brush)
        .part(brush.wide_picture(product.picture.as_ref(), SCREEN, 0.0))
        .part(words)
        .button("Add to cart", 12.0)
        .draw()
}

/// A message about several products, which `opens` shows.
pub(super) fn products(
    header: &str,
    sections: &[ProductSection],
    text: &str,
    footer: &str,
    opens: &str,
    brush: &Brush,
) -> AnyElement {
    let all = || sections.iter().flat_map(|section| &section.products);
    let title = if header.is_empty() { "Header" } else { header };
    let picture = all().next().and_then(|product| product.picture.as_ref());
    Bubble::new(brush.zoom)
        .lower(5.0)
        .part(brush.picture_box(picture, title.to_owned(), [items(all().count())]))
        .text(&Formatted::new(text))
        .footer(footer)
        .button(brush.opens(0, button(None, opens, brush.zoom)))
        .draw()
}

/// The opened list of several products under their titles.
pub(super) fn products_sheet(
    header: &str,
    sections: &[ProductSection],
    brush: &Brush,
) -> AnyElement {
    sections
        .iter()
        .fold(Sheet::new(header.to_owned(), brush), |sheet, section| {
            rows(sheet.heading(&section.title), &section.products, brush)
        })
        .button("View cart", 12.0)
        .draw()
}

/// A message with a card for each product. The cards open the product, or a website when they
/// have a `label` for it.
pub(super) fn product_cards(
    products: &[Product],
    label: Option<&str>,
    text: &str,
    brush: &Brush,
    cx: &mut App,
) -> Vec<AnyElement> {
    let zoom = brush.zoom;
    let all = products.iter().enumerate().map(|(place, product)| {
        let card = Bubble::new(zoom)
            .card()
            .part(brush.wide_picture(product.picture.as_ref(), CARD, 7.0))
            .part(brush.name_and_price(product));
        match label {
            Some(label) => card.button(button(Some(icons::EXTERNAL_LINK), label, zoom)),
            None => card.button(brush.opens(place, button(None, "View", zoom))),
        }
    });
    vec![
        Bubble::new(zoom).text(&Formatted::new(text)).draw(),
        cards(brush, all.collect(), cx),
    ]
}
