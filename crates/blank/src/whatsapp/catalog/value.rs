//! The field for a value of a template that stands for products of the catalog.

use std::collections::BTreeMap;

use blank_theme::ActiveTheme;
use blank_ui::icons;
use blank_whatsapp::{
    Product, ProductSection,
    rules::{
        message::{FEWEST_CARDS, MOST_CARDS},
        values::{read_sections, write_sections},
    },
};
use gpui::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable, Render, Subscription,
    Task, Window, div, prelude::*, px, svg,
};

use super::{
    picker::{Many, ProductPicker, ProductsChosen},
    picture::{SMALL, product_files},
    read_products::{read_products, shown},
    sections::{SectionsEvent, SectionsWindow},
};
use crate::{
    store::Store,
    whatsapp::{
        Frame,
        chats::Files,
        parts::{
            FieldLook,
            amount::count,
            form_frame,
            sample_products::{IN_A_LIST, ON_CARDS},
        },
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
    /// Products in sections with titles.
    Sections,
}

/// Other products were chosen.
pub struct ProductsChanged;

/// A field that shows the chosen products, and opens the catalog to choose others.
pub struct ProductsField {
    frame: Frame,
    of: ProductsOf,
    /// The chosen products. Only sections have more than one of these, or a title.
    sections: Vec<ProductSection>,
    files: Entity<Files>,
    picker: Entity<ProductPicker>,
    window: Option<(Entity<SectionsWindow>, Subscription)>,
    /// What held the keys before the window opened.
    before: Option<FocusHandle>,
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
        let (of_picker, small) = (frame.clone(), files.clone());
        let picker = cx.new(|cx| ProductPicker::new(of_picker, small, FIELD, window, cx));
        let heard = cx.subscribe(&picker, |this, _, event: &ProductsChosen, cx| {
            let chosen = ProductSection {
                title: String::new(),
                products: event.0.clone(),
            };
            this.take(vec![chosen], cx);
        });
        let mut this = Self {
            frame,
            of,
            sections: Vec::new(),
            files,
            picker,
            window: None,
            before: None,
            bad: false,
            reading: None,
            _heard: heard,
        };
        this.set(value, cx);
        this
    }

    fn take(&mut self, sections: Vec<ProductSection>, cx: &mut Context<Self>) {
        self.sections = sections;
        cx.emit(ProductsChanged);
        cx.notify();
    }

    /// Puts other products in, and reads what they are called.
    pub fn set(&mut self, value: &str, cx: &mut Context<Self>) {
        let sections = match self.of {
            _ if value.is_empty() => Vec::new(),
            ProductsOf::Sections => read_sections(value),
            _ => {
                let codes = value.split(',').map(|code| code.trim().to_string());
                vec![(String::new(), codes.collect())]
            }
        };
        let codes: Vec<String> = sections
            .iter()
            .flat_map(|(_, codes)| codes.clone())
            .collect();
        let came = move |this: &mut Self, read: Vec<_>, cx: &mut Context<Self>| {
            let read: BTreeMap<String, Product> = read
                .iter()
                .map(|line| (shown(line).code, shown(line)))
                .collect();
            let sections = sections.into_iter().map(|(title, codes)| ProductSection {
                title,
                products: codes
                    .iter()
                    .filter_map(|code| read.get(code).cloned())
                    .collect(),
            });
            this.take(sections.collect(), cx);
        };
        self.sections.clear();
        self.reading = match codes.is_empty() {
            true => None,
            false => read_products(&self.frame, codes, cx, came),
        };
        cx.notify();
    }

    /// The codes of the chosen products, as the functions take them.
    pub fn value(&self) -> String {
        let codes = |section: &ProductSection| -> Vec<String> {
            let products = section.products.iter();
            products.map(|product| product.code.clone()).collect()
        };
        let sections = self.sections.iter();
        match self.of {
            ProductsOf::Sections => {
                let sections = sections.map(|section| (section.title.clone(), codes(section)));
                write_sections(&sections.collect::<Vec<_>>())
            }
            _ => sections.flat_map(codes).collect::<Vec<_>>().join(","),
        }
    }

    /// The chosen products.
    pub fn products(&self) -> impl Iterator<Item = &Product> {
        self.sections.iter().flat_map(|section| &section.products)
    }

    pub fn set_bad(&mut self, bad: bool, cx: &mut Context<Self>) {
        if self.bad != bad {
            self.bad = bad;
            cx.notify();
        }
    }

    /// What the field says about so many products in so many sections, the first of which is
    /// `first`.
    fn words(&self, sections: usize, products: usize, first: &Product) -> String {
        let of = |many: usize, one: &str| match many {
            1 => format!("1 {one}"),
            many => format!("{} {one}s", count(many as u64)),
        };
        match self.of {
            ProductsOf::One => first.name.clone(),
            ProductsOf::Cards => of(products, "product"),
            ProductsOf::Sections => {
                format!("{}, {}", of(sections, "section"), of(products, "product"))
            }
        }
    }

    /// What stands in grey while nothing is chosen: the products that the phone shows.
    fn hint(&self, cx: &App) -> String {
        let store = self.frame.store().map(|store| store.read(cx));
        let products = store.map_or(&[][..], |store| store.whatsapp_products());
        let most = match self.of {
            ProductsOf::Cards => ON_CARDS,
            _ => IN_A_LIST,
        };
        let first = products.first();
        let words = first.map(|first| self.words(1, products.len().min(most), first));
        words.unwrap_or_else(|| "None".to_string())
    }

    fn open(&mut self, click: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.of == ProductsOf::Sections {
            let (frame, files) = (self.frame.clone(), self.files.clone());
            let sections = self.sections.clone();
            let shown = cx.new(|cx| SectionsWindow::new(frame, files, sections, window, cx));
            let heard = cx.subscribe_in(
                &shown,
                window,
                |this, _, event: &SectionsEvent, window, cx| {
                    this.window = None;
                    if let Some(before) = this.before.take() {
                        window.focus(&before, cx);
                    }
                    if let SectionsEvent::Done(sections) = event {
                        this.take(sections.clone(), cx);
                    }
                    cx.notify();
                },
            );
            self.before = window.focused(cx);
            window.focus(&shown.focus_handle(cx), cx);
            self.window = Some((shown, heard));
            cx.notify();
            return;
        }
        let many = (self.of == ProductsOf::Cards).then_some(Many {
            least: FEWEST_CARDS,
            most: Some(MOST_CARDS),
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
        let words = first.map(|first| self.words(self.sections.len(), count, first));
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
            .children(self.window.as_ref().map(|(window, _)| window.clone()))
    }
}
