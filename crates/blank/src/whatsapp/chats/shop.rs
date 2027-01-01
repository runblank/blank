//! Reads what the messages of a chat need of the catalog to be shown.

use std::{
    collections::{BTreeSet, HashMap},
    rc::Rc,
};

use blank_protocol::whatsapp::ProductLine;
use blank_whatsapp::Content;
use gpui::{Context, Task};

use super::{ChatMessage, sold::Shop};
use crate::whatsapp::{Frame, catalog::read_products::read_products, links::one::read_shown_name};

/// What the messages of the open chat need, read once for each of it.
pub struct ShopHere {
    frame: Frame,
    shop: Shop,
    /// The number of the business the chat is on.
    number: String,
    /// The products that were ordered here.
    codes: BTreeSet<String>,
    shows_catalog: bool,
    reading_name: Option<Task<()>>,
    reading_products: Option<Task<()>>,
}

impl ShopHere {
    pub fn new(frame: Frame) -> Self {
        Self {
            frame,
            shop: Shop::default(),
            number: String::new(),
            codes: BTreeSet::new(),
            shows_catalog: false,
            reading_name: None,
            reading_products: None,
        }
    }

    pub fn shop(&self) -> &Shop {
        &self.shop
    }

    /// Takes the messages that are here now, in a chat on `number`.
    pub fn look_at(&mut self, number: &str, messages: &[ChatMessage], cx: &mut Context<Self>) {
        if self.number != number {
            self.number = number.to_string();
            self.shows_catalog = false;
        }
        let mut codes = BTreeSet::new();
        let mut shows_catalog = false;
        for message in messages {
            match &message.content {
                Content::Order(order) => {
                    codes.extend(order.items.iter().filter_map(|item| item.code.clone()));
                }
                Content::Catalog { .. } => shows_catalog = true,
                _ => {}
            }
        }
        if shows_catalog && !self.shows_catalog {
            self.shows_catalog = true;
            self.read_name(cx);
        }
        if !codes.is_subset(&self.codes) {
            self.codes = codes;
            self.read_again(cx);
        }
    }

    fn read_name(&mut self, cx: &mut Context<Self>) {
        let (frame, number) = (self.frame.clone(), Some(self.number.clone()));
        self.reading_name = read_shown_name(&frame, number, cx, |this, name, cx| {
            this.shop.business = name.into();
            cx.notify();
        });
    }

    /// Reads the ordered products, when there are any.
    pub fn read_again(&mut self, cx: &mut Context<Self>) {
        if self.codes.is_empty() {
            return;
        }
        let (frame, codes) = (self.frame.clone(), self.codes.iter().cloned().collect());
        let came = |this: &mut Self, products: Vec<ProductLine>, cx: &mut Context<Self>| {
            let products = products.into_iter().map(|it| (it.code.clone(), it));
            this.shop.products = Rc::new(products.collect::<HashMap<_, _>>());
            cx.notify();
        };
        self.reading_products = read_products(&frame, codes, cx, came);
    }
}
