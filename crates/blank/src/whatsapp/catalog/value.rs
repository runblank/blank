//! The field for a value of a template that stands for products of the catalog.

use std::collections::BTreeMap;

use blank_theme::ActiveTheme;
use blank_ui::icons;
use blank_whatsapp::{
    Product,
    rules::message::{FEWEST_CARDS, MOST_CARDS},
};
use gpui::{
    App, ClickEvent, Context, Entity, EventEmitter, Render, Subscription, Task, Window, div,
    prelude::*, px, svg,
};

use super::{
    picker::{Many, ProductPicker, ProductsChosen},
    picture::{SMALL, product_files},
    read_products::{read_products, shown},
};
use crate::{
    store::Store,
    whatsapp::{
        Frame,
        parts::{FieldLook, amount::count, form_frame, sample_products::ON_CARDS},
    },
};

/// How high the field is.
const FIELD: f32 = 30.0;

/// What the value stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProductsOf {
    /// One product.
    One,
    /// The products on cards to slide through.
    Cards,
}

/// Other products were chosen.
pub struct ProductsChanged;

/// A field that shows the chosen products, and opens the catalog to choose others.
pub struct ProductsField {
    frame: Frame,
    of: ProductsOf,
    chosen: Vec<Product>,
    picker: Entity<ProductPicker>,
    bad: bool,
    reading: Option<Task<()>>,
    _heard: Subscription,
}

impl EventEmitter<ProductsChanged> for ProductsField {}

impl ProductsField {
    /// The field with a value that is written like the functions take it.
    pub fn new(of: ProductsOf, value: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let frame = Frame::of_store(Store::shared(cx));
        let files = product_files(&frame, SMALL, SMALL, cx);
        let of_picker = frame.clone();
        let picker = cx.new(|cx| ProductPicker::new(of_picker, files, FIELD, window, cx));
        let heard = cx.subscribe(&picker, |this, _, event: &ProductsChosen, cx| {
            this.take(event.0.clone(), cx);
        });
        let mut this = Self {
            frame,
            of,
            chosen: Vec::new(),
            picker,
            bad: false,
            reading: None,
            _heard: heard,
        };
        this.set(value, cx);
        this
    }

    fn take(&mut self, chosen: Vec<Product>, cx: &mut Context<Self>) {
        self.chosen = chosen;
        cx.emit(ProductsChanged);
        cx.notify();
    }

    /// Puts other products in, and reads what they are called.
    pub fn set(&mut self, value: &str, cx: &mut Context<Self>) {
        let codes = value.split(',').map(str::trim);
        let codes = codes.filter(|code| !code.is_empty());
        let codes: Vec<String> = codes.map(str::to_string).collect();
        let order = codes.clone();
        let came = move |this: &mut Self, read: Vec<_>, cx: &mut Context<Self>| {
            let read: BTreeMap<String, Product> = read
                .iter()
                .map(|line| (shown(line).code, shown(line)))
                .collect();
            let products = order.iter().filter_map(|code| read.get(code).cloned());
            this.take(products.collect(), cx);
        };
        self.chosen.clear();
        self.reading = match codes.is_empty() {
            true => None,
            false => read_products(&self.frame, codes, cx, came),
        };
        cx.notify();
    }

    /// The codes of the chosen products, as the functions take them.
    pub fn value(&self) -> String {
        let codes = self.chosen.iter().map(|product| product.code.clone());
        codes.collect::<Vec<_>>().join(",")
    }

    /// The chosen products.
    pub fn products(&self) -> impl Iterator<Item = &Product> {
        self.chosen.iter()
    }

    pub fn set_bad(&mut self, bad: bool, cx: &mut Context<Self>) {
        if self.bad != bad {
            self.bad = bad;
            cx.notify();
        }
    }

    /// What the field says about so many products, the first of which is `first`.
    fn words(&self, products: usize, first: &Product) -> String {
        match self.of {
            ProductsOf::One => first.name.clone(),
            ProductsOf::Cards => match products {
                1 => "1 product".to_string(),
                many => format!("{} products", count(many as u64)),
            },
        }
    }

    /// What stands in grey while nothing is chosen: the products that the phone shows.
    fn hint(&self, cx: &App) -> String {
        let store = self.frame.store().map(|store| store.read(cx));
        let products = store.map_or(&[][..], |store| store.whatsapp_products());
        let first = products.first();
        let words = first.map(|first| self.words(products.len().min(ON_CARDS), first));
        words.unwrap_or_else(|| "None".to_string())
    }

    fn open(&mut self, click: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let many = (self.of == ProductsOf::Cards).then_some(Many {
            least: FEWEST_CARDS,
            most: MOST_CARDS,
        });
        let chosen = self.products().cloned().collect();
        self.picker.update(cx, |picker, cx| {
            picker.toggle(chosen, many, click, window, cx);
        });
        cx.notify();
    }
}

impl Render for ProductsField {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let count = self.products().count();
        let first = self.products().next();
        let words = first.map(|first| self.words(count, first));
        let (ink, words) = match words {
            Some(words) => (colors.ink, words),
            None => (colors.hint, self.hint(cx)),
        };
        let look = FieldLook {
            bad: self.bad,
            disabled: false,
        };
        let open = self.picker.read(cx).is_open();
        let field = form_frame(look, open, cx)
            .id("products")
            .h(px(FIELD))
            .gap(px(5.0))
            .px(px(9.0))
            .cursor_pointer()
            .on_click(cx.listener(|this, click, window, cx| this.open(click, window, cx)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(ink)
                    .child(words),
            )
            .child(
                svg()
                    .data(icons::CHEVRON_DOWN)
                    .flex_none()
                    .size(px(13.0))
                    .text_color(colors.soft),
            );
        div()
            .relative()
            .w_full()
            .child(field)
            .child(self.picker.clone())
    }
}
