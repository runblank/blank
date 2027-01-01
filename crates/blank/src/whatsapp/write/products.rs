//! The windows that show something from the catalog: all of it, one product or several.

use blank_protocol::whatsapp::{Listed, ProductLine};
use blank_theme::ActiveTheme;
use blank_ui::{
    Button, icons,
    sizes::{CONTROL_HEIGHT, CORNER_SMALL},
};
use blank_whatsapp::{
    Content, FileRef, Product,
    rules::message::{FEWEST_CARDS, LONGEST_BODY, LONGEST_HEADER, MOST_CARDS, MOST_PRODUCTS},
};
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Entity, FontWeight, ImageSource, Subscription, Task,
    Window, div, prelude::*, px, svg,
};

use super::{fields::counted, rows::more_button, say::SayDialog};
use crate::whatsapp::{
    Frame, Show,
    catalog::{
        picker::{Many, ProductPicker, ProductsChosen, can_sell},
        picture::{SMALL, pictures_here, product_files, row_picture},
        read_products::{read_first, shown},
        rows::price,
    },
    chats::Files,
    parts::{FieldLook, FormCell, form_frame},
};

/// The field of the one product a message is about.
const PRODUCT: &str = "product";

/// The products of a message with cards.
const PRODUCTS: &str = "products";

/// The most sections the products of one message can stand in.
const MOST_SECTIONS: usize = 10;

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
    /// What opens under the field that was clicked last, with the name of the field.
    picker: Option<(String, Entity<ProductPicker>, Subscription)>,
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
        picker.is_some_and(|(_, picker, _)| picker.update(cx, |picker, cx| picker.close(cx)))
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

    /// How many products can be chosen together for the field `at`.
    fn many(&mut self, at: &str) -> Option<Many> {
        match &self.written.content {
            Content::ProductCards { .. } => Some(Many {
                least: FEWEST_CARDS,
                most: MOST_CARDS,
            }),
            Content::Products { .. } => {
                let here = self.written.products(at).map_or(0, |it| it.len());
                let others = self.products_in_all() - here;
                Some(Many {
                    least: 1,
                    most: MOST_PRODUCTS.saturating_sub(others),
                })
            }
            _ => None,
        }
    }

    fn products_in_all(&self) -> usize {
        match &self.written.content {
            Content::ProductCards { products, .. } => products.len(),
            Content::Products { sections, .. } => {
                sections.iter().map(|section| section.products.len()).sum()
            }
            _ => 0,
        }
    }

    /// The one product the message is about.
    fn product(&self) -> Option<&Product> {
        match &self.written.content {
            Content::Catalog { product, .. } => product.as_ref(),
            Content::Product { product, .. } => Some(product).filter(|it| !it.code.is_empty()),
            _ => None,
        }
    }

    /// Opens the products under the field `at`, or closes them.
    fn choose_products(
        &mut self,
        at: &str,
        under: f32,
        click: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let many = self.many(at);
        let chosen = match self.written.products(at) {
            Some(products) => products.clone(),
            None => self.product().cloned().into_iter().collect(),
        };
        let frame = self.frame().clone();
        let Some(goods) = &mut self.goods else {
            return;
        };
        if goods.picker.as_ref().is_none_or(|(of, ..)| of != at) {
            let files = goods.small.clone();
            let picker = cx.new(|cx| ProductPicker::new(frame, files, under, window, cx));
            let name = at.to_string();
            let heard = cx.subscribe(&picker, move |this, _, event: &ProductsChosen, cx| {
                this.take_products(&name, &event.0, cx);
            });
            goods.picker = Some((at.to_string(), picker, heard));
        }
        if let Some((_, picker, _)) = &goods.picker {
            picker.update(cx, |picker, cx| {
                picker.toggle(chosen, many, click, window, cx);
            });
        }
        cx.notify();
    }

    fn take_products(&mut self, at: &str, chosen: &[Product], cx: &mut Context<Self>) {
        if let Some(products) = self.written.products(at) {
            *products = chosen.to_vec();
        } else if let Some(chosen) = chosen.first() {
            match &mut self.written.content {
                Content::Catalog { product, .. } => *product = Some(chosen.clone()),
                Content::Product { product, .. } => *product = chosen.clone(),
                _ => {}
            }
        }
        self.mistakes.reached(at);
        self.changed(cx);
    }

    /// What is open under the field `at`.
    fn picker(&self, at: &str) -> Option<Entity<ProductPicker>> {
        let (of, picker, _) = self.goods.as_ref()?.picker.as_ref()?;
        (of == at).then(|| picker.clone())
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
            Show::SeveralProducts => {
                let header = self.cell("Header", "header", counted(LONGEST_HEADER), window, cx);
                let mut all = vec![header.into_any_element(), message.into_any_element()];
                all.extend(self.product_sections(window, cx));
                all.push(self.footer(window, cx).into_any_element());
                all
            }
            Show::ProductCards => {
                let rows = self.product_rows(PRODUCTS, "Choose products", false, cx);
                let products = FormCell::new("Products")
                    .close()
                    .mistakes(self.mistakes.at(PRODUCTS))
                    .child(rows);
                let count = format!("{} of {MOST_CARDS} products", self.products_in_all());
                let count = div().flex().justify_end().child(count);
                vec![
                    message.into_any_element(),
                    products.into_any_element(),
                    count.text_color(cx.theme().colors.soft).into_any_element(),
                ]
            }
        }
    }

    /// The field with the one product of the message.
    fn one_product(&self, label: &'static str, cx: &mut Context<Self>) -> FormCell {
        let picker = self.picker(PRODUCT);
        let open = picker.as_ref().is_some_and(|it| it.read(cx).is_open());
        let product = self.product();
        let goods = self.goods.as_ref();
        let picture = goods.zip(product);
        let picture = picture.map(|(goods, it)| row_picture(&goods.small, it.picture.as_ref(), cx));
        let name = product.map(|product| product.name.clone());
        let field = form_frame(FieldLook::default(), open, cx)
            .id(PRODUCT)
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
                this.choose_products(PRODUCT, FIELD_HEIGHT, click, window, cx);
            }));
        let field = div().relative().child(field).children(picker);
        FormCell::new(label).close().child(field)
    }

    /// The products chosen for the field `at`, and the button that chooses them.
    fn product_rows(
        &mut self,
        at: &str,
        words: &'static str,
        full: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let products = self.written.products(at).cloned().unwrap_or_default();
        let rows = products.iter().enumerate();
        let rows: Vec<Div> = rows
            .map(|(place, product)| self.product_row(format!("{at}.{place}"), product, cx))
            .collect();
        let name = at.to_string();
        let more = more_button(at, words, full, cx).when(!full, |this| {
            this.on_click(cx.listener(move |this, click, window, cx| {
                this.choose_products(&name, CONTROL_HEIGHT, click, window, cx);
            }))
        });
        let more = div().relative().child(more).children(self.picker(at));
        let more = div().flex().ml(px(-8.0)).child(more);
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .children(rows)
            .child(more)
    }

    /// One chosen product: its picture, its name, what it costs and the cross that takes it
    /// away.
    fn product_row(&self, at: String, product: &Product, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let goods = self.goods.as_ref();
        let picture = goods.map(|goods| row_picture(&goods.small, product.picture.as_ref(), cx));
        let cross = div()
            .id(format!("remove-{at}"))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(22.0))
            .ml(px(5.0))
            .mr(px(-5.0))
            .rounded(px(CORNER_SMALL))
            .cursor_pointer()
            .hover(move |style| style.bg(colors.fill))
            .on_click(cx.listener(move |this, _, _, cx| this.remove(&at, cx)))
            .child(svg().data(icons::X).size(px(12.0)).text_color(colors.soft));
        div()
            .flex()
            .items_center()
            .gap(px(9.0))
            .min_h(px(34.0))
            .children(picture)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(product.name.clone()),
            )
            .children(
                product
                    .price
                    .as_ref()
                    .map(|it| div().flex_none().child(price(it))),
            )
            .child(cross)
    }

    /// The sections with products, each in its box, and under them how many products there are.
    fn product_sections(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let sections: Vec<usize> = match &self.written.content {
            Content::Products { sections, .. } => {
                let sections = sections.iter();
                sections.map(|section| section.products.len()).collect()
            }
            _ => Vec::new(),
        };
        let count = self.products_in_all();
        let mut all = Vec::new();
        for (place, products) in sections.iter().enumerate() {
            let at = format!("sections.{place}.products");
            let full = count >= MOST_PRODUCTS && *products == 0;
            let rows = self.product_rows(&at, "Add products", full, cx);
            let section = self.section_box(place, sections.len() < 2, rows, window, cx);
            all.push(section.into_any_element());
        }
        let more = Button::new("add-sections", "Add section")
            .plain()
            .icon(icons::PLUS)
            .disabled(sections.len() >= MOST_SECTIONS)
            .on_click(cx.listener(|this, _, _, cx| this.add("sections", cx)));
        let end = div()
            .flex()
            .items_center()
            .justify_between()
            .text_color(cx.theme().colors.soft)
            .child(more)
            .child(format!("{count} of {MOST_PRODUCTS} products"));
        all.push(end.into_any_element());
        all
    }
}
