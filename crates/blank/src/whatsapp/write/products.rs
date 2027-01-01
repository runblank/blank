//! The windows that show something from the catalog: all of it, one product or several.

use blank_protocol::whatsapp::{Listed, ProductLine};
use blank_theme::ActiveTheme;
use blank_ui::icons;
use blank_whatsapp::{Content, FileRef, Product, rules::message::LONGEST_BODY};
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, ImageSource, Subscription, Task, Window, div,
    prelude::*, px, svg,
};

use super::say::SayDialog;
use crate::whatsapp::{
    Frame, Show,
    catalog::{
        picker::{ProductPicker, ProductsChosen, can_sell},
        picture::{SMALL, pictures_here, product_files, row_picture},
        read_products::{read_first, shown},
    },
    chats::Files,
    parts::{FieldLook, FormCell, form_frame},
};

/// How high the field with one product is.
const FIELD_HEIGHT: f32 = 38.0;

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
    /// The small pictures in the window, and the large ones on the phone.
    small: Entity<Files>,
    large: Entity<Files>,
    /// What opens under the field with the one product.
    picker: Option<(Entity<ProductPicker>, Subscription)>,
    _reading: Option<Task<()>>,
    _pictures: [Subscription; 2],
}

impl Goods {
    pub fn new(frame: &Frame, cx: &mut Context<SayDialog>) -> Self {
        let small = product_files(frame, SMALL, SMALL, cx);
        let large = product_files(frame, ON_PHONE_SIZE.0, ON_PHONE_SIZE.1, cx);
        let pictures = [&small, &large].map(|files| cx.observe(files, |_, _, cx| cx.notify()));
        Self {
            first: Vec::new(),
            small,
            large,
            picker: None,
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

    pub fn close_picker(&self, cx: &mut App) -> bool {
        let picker = self.picker.as_ref();
        picker.is_some_and(|(picker, _)| picker.update(cx, |picker, cx| picker.close(cx)))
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

    /// The one product the message is about.
    fn product(&self) -> Option<&Product> {
        match &self.written.content {
            Content::Catalog { product, .. } => product.as_ref(),
            Content::Product { product, .. } => Some(product).filter(|it| !it.code.is_empty()),
            _ => None,
        }
    }

    /// Opens the products under the field, or closes them.
    fn choose_product(&mut self, click: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = self.product().cloned().into_iter().collect();
        let frame = self.frame().clone();
        let Some(goods) = &mut self.goods else {
            return;
        };
        let files = goods.small.clone();
        let (picker, _) = goods.picker.get_or_insert_with(|| {
            let picker = cx.new(|cx| ProductPicker::new(frame, files, FIELD_HEIGHT, window, cx));
            let heard = cx.subscribe(&picker, |this, _, event: &ProductsChosen, cx| {
                this.take_product(&event.0, cx);
            });
            (picker, heard)
        });
        picker.update(cx, |picker, cx| {
            picker.toggle(chosen, None, click, window, cx);
        });
        cx.notify();
    }

    fn take_product(&mut self, chosen: &[Product], cx: &mut Context<Self>) {
        let Some(chosen) = chosen.first() else {
            return;
        };
        match &mut self.written.content {
            Content::Catalog { product, .. } => *product = Some(chosen.clone()),
            Content::Product { product, .. } => *product = chosen.clone(),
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
        let message = self.message(LONGEST_BODY, window, cx);
        match what {
            Show::Catalog => vec![
                message.into_any_element(),
                self.one_product("Picture", cx).into_any_element(),
                self.footer(window, cx).into_any_element(),
            ],
            Show::OneProduct => vec![
                self.one_product("Product", cx).into_any_element(),
                message.optional().into_any_element(),
                self.footer(window, cx).into_any_element(),
            ],
            Show::SeveralProducts => vec![
                message.into_any_element(),
                self.footer(window, cx).into_any_element(),
            ],
            Show::ProductCards => vec![message.into_any_element()],
        }
    }

    /// The field with the one product of the message.
    fn one_product(&self, label: &'static str, cx: &mut Context<Self>) -> FormCell {
        let picker = self.goods.as_ref().and_then(|goods| goods.picker.as_ref());
        let picker = picker.map(|(picker, _)| picker.clone());
        let open = picker.as_ref().is_some_and(|it| it.read(cx).is_open());
        let product = self.product();
        let goods = self.goods.as_ref();
        let picture = goods.zip(product);
        let picture = picture.map(|(goods, it)| row_picture(&goods.small, it.picture.as_ref(), cx));
        let name = product.map(|product| product.name.clone());
        let field = form_frame(FieldLook::default(), open, cx)
            .id("product")
            .h(px(FIELD_HEIGHT))
            .pl(px(5.0))
            .pr(px(9.0))
            .gap(px(9.0))
            .cursor_pointer()
            .children(picture)
            .child(div().flex_1().min_w_0().truncate().children(name))
            .child(
                svg()
                    .data(icons::CHEVRON_DOWN)
                    .flex_none()
                    .size(px(13.0))
                    .text_color(cx.theme().colors.soft),
            )
            .on_click(cx.listener(|this, click, window, cx| {
                this.choose_product(click, window, cx);
            }));
        let field = div().relative().child(field).children(picker);
        FormCell::new(label).close().child(field)
    }
}
