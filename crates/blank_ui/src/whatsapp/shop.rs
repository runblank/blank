use blank_whatsapp::{FileRef, Money, Product};
use gpui::{AnyElement, Div, FontWeight, div, prelude::*};

use super::{
    Formatted,
    brush::Brush,
    bubble::{Bubble, button},
    colors,
    sheet::Sheet,
};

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
    fn small_picture(&self, file: Option<&FileRef>, size: f32, round: f32) -> Div {
        let zoom = self.zoom;
        self.picture(file, (round, round), 14.0)
            .flex_none()
            .size(zoom.px(size))
            .bg(colors::row_line())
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
