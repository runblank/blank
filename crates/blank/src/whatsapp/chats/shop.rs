//! Reads what the messages of a chat need of the catalog to be shown.

use std::{
    collections::{BTreeSet, HashMap},
    rc::Rc,
};

use blank_protocol::{
    Nothing, call,
    whatsapp::{CatalogSetup, ProductLine},
};
use blank_whatsapp::{Content, OrderItem};
use gpui::{Context, Task};

use super::{ChatMessage, permission::asks_to_call, sold::Shop};
use crate::whatsapp::{
    Frame, catalog::read_products::read_products, links::one::read_shown_name, parts::ask,
    payments::order::order_in,
};

/// What the messages of the open chat need, read once for each of it.
pub struct ShopHere {
    frame: Frame,
    shop: Shop,
    /// The number of the business the chat is on.
    number: String,
    /// The products that were ordered here.
    codes: BTreeSet<String>,
    shows_name: bool,
    reading_name: Option<Task<()>>,
    reading_products: Option<Task<()>>,
    reading_setup: Option<Task<()>>,
}

impl ShopHere {
    pub fn new(frame: Frame) -> Self {
        Self {
            frame,
            shop: Shop::default(),
            number: String::new(),
            codes: BTreeSet::new(),
            shows_name: false,
            reading_name: None,
            reading_products: None,
            reading_setup: None,
        }
    }

    pub fn shop(&self) -> &Shop {
        &self.shop
    }

    /// Takes the messages that are here now, in a chat on `number`.
    pub fn look_at(&mut self, number: &str, messages: &[ChatMessage], cx: &mut Context<Self>) {
        if self.number != number {
            self.number = number.to_string();
            self.shows_name = false;
            self.shop.takes_payment = self.takes_payment(cx);
        }
        let mut codes = BTreeSet::new();
        let mut shows_name = false;
        for message in messages {
            if let Some(asked) = order_in(&message.content) {
                codes.extend(ordered(&asked.items));
            }
            match &message.content {
                Content::Order(order) => codes.extend(ordered(&order.items)),
                Content::Catalog { .. } => shows_name = true,
                content => shows_name |= asks_to_call(content),
            }
        }
        if shows_name && !self.shows_name {
            self.shows_name = true;
            self.read_name(cx);
        }
        if !codes.is_subset(&self.codes) {
            self.codes = codes;
            self.read_again(cx);
        }
    }

    /// Payments in a chat are only for numbers of India.
    fn takes_payment(&self, cx: &Context<Self>) -> bool {
        let store = self.frame.store().map(|store| store.read(cx));
        let standing = store.and_then(|store| store.whatsapp());
        let mut numbers = standing.iter().flat_map(|standing| &standing.numbers);
        let here = numbers.find(|number| number.name == self.number);
        here.is_some_and(|number| number.phone.starts_with("+91"))
    }

    fn read_name(&mut self, cx: &mut Context<Self>) {
        let (frame, number) = (self.frame.clone(), Some(self.number.clone()));
        self.reading_name = read_shown_name(&frame, number, cx, |this, name, cx| {
            this.shop.business = name.into();
            cx.notify();
        });
    }

    /// Reads the ordered products and where orders go, when there is an order here.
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
        let came = |this: &mut Self, setup: Option<CatalogSetup>, cx: &mut Context<Self>| {
            let list = setup.and_then(|setup| setup.orders_go_to);
            let store = this.frame.store().map(|store| store.read(cx));
            this.shop.orders_go_to = list.zip(store).and_then(|(list, store)| {
                let found = store.lists().iter().find(|it| it.id == list);
                found.map(|found| (list, found.name.clone().into()))
            });
            cx.notify();
        };
        self.reading_setup = ask::<call::WhatsAppCatalogSetup, _>(&frame, Nothing {}, cx, came);
    }
}

/// The codes of the products in an order.
fn ordered(items: &[OrderItem]) -> impl Iterator<Item = String> {
    items.iter().filter_map(|item| item.code.clone())
}
