//! The windows that show something from the catalog: all of it, one product or several.

use blank_protocol::whatsapp::{Listed, ProductLine};
use blank_whatsapp::{Content, FileRef, Product, rules::message::LONGEST_BODY};
use gpui::{AnyElement, App, Context, Entity, ImageSource, Subscription, Task, Window, prelude::*};

use super::say::SayDialog;
use crate::whatsapp::{
    Frame, Show,
    catalog::{
        picker::can_sell,
        picture::{pictures_here, product_files},
        read_products::{read_first, shown},
    },
    chats::Files,
};

/// How many products are looked through for the first ones that are in stock.
const LOOK_THROUGH: u64 = 50;

/// How many of them the phone shows in the opened catalog.
const ON_PHONE: usize = 6;

/// How wide and high the pictures are on the phone.
const ON_PHONE_SIZE: (f32, f32) = (290.0, 194.0);

/// What these windows need of the catalog.
pub struct Goods {
    /// The first products of the catalog that are in stock.
    first: Vec<Product>,
    /// The pictures on the phone.
    large: Entity<Files>,
    _reading: Option<Task<()>>,
    _pictures: Subscription,
}

impl Goods {
    pub fn new(frame: &Frame, cx: &mut Context<SayDialog>) -> Self {
        let large = product_files(frame, ON_PHONE_SIZE.0, ON_PHONE_SIZE.1, cx);
        let pictures = cx.observe(&large, |_, _, cx| cx.notify());
        Self {
            first: Vec::new(),
            large,
            _reading: read_first(frame, LOOK_THROUGH, cx, SayDialog::first_products),
            _pictures: pictures,
        }
    }

    /// The products the opened catalog shows on the phone.
    pub fn on_phone(&self) -> Vec<Product> {
        self.first.iter().take(ON_PHONE).cloned().collect()
    }

    /// The pictures on the phone that are here by now.
    pub fn pictures(&self, content: &Content, cx: &App) -> Vec<(FileRef, ImageSource)> {
        let mut shown = self.on_phone();
        match content {
            Content::Catalog { product, .. } => shown.extend(product.clone()),
            Content::Product { product, .. } => shown.push(product.clone()),
            Content::ProductCards { products, .. } => shown.extend(products.iter().cloned()),
            Content::Products { sections, .. } => {
                let products = sections.iter().flat_map(|section| &section.products);
                shown.extend(products.cloned());
            }
            _ => {}
        }
        pictures_here(&self.large, &shown, cx)
    }
}

impl SayDialog {
    /// The start of the catalog is read: a message about one product begins with the first one
    /// that is in stock.
    fn first_products(&mut self, read: Listed<ProductLine>, cx: &mut Context<Self>) {
        let Some(goods) = &mut self.goods else {
            return;
        };
        let in_stock = read.rows.iter().filter(|product| can_sell(product));
        goods.first = in_stock.map(shown).collect();
        let first = goods.first.first().cloned();
        match &mut self.written.content {
            Content::Catalog {
                product, products, ..
            } => {
                *product = product.take().or(first);
                *products = u32::try_from(read.total).unwrap_or(u32::MAX);
            }
            Content::Product { product, .. } if product.code.is_empty() => {
                if let Some(first) = first {
                    *product = first;
                }
            }
            _ => {}
        }
        self.changed(cx);
    }

    /// The fields of a message that shows something from the catalog.
    pub(super) fn show(
        &mut self,
        what: Show,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let message = self.message(LONGEST_BODY, window, cx).into_any_element();
        let footer = (what != Show::ProductCards).then(|| self.footer(window, cx));
        let footer = footer.map(IntoElement::into_any_element);
        [message].into_iter().chain(footer).collect()
    }
}
