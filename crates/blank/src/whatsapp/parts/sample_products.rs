//! Products of the catalog in a template that nobody has chosen products for yet, and an order
//! in one that is about an order.

use blank_whatsapp::{
    Money, OrderItem, OrderState, OrderStatus, PayButton, Payment, Product, ProductSection,
    SentSpecial, SentTemplate, TemplateKind,
};

use crate::whatsapp::payments::CURRENCY;

/// How many products a list and the cards to slide through show.
pub const IN_A_LIST: usize = 6;
pub const ON_CARDS: usize = 3;

/// The order of a template: its number, how far it is, what it costs without a product, its tax
/// and its delivery.
pub const ORDER: &str = "1081";
pub const STATE: OrderState = OrderState::Shipped;
pub const AMOUNT: &str = "13,400";
const TAX: f64 = 2412.0;
const DELIVERY: f64 = 600.0;

/// Shows the first of `products` where a template of this kind shows some, and an order where
/// it is about one.
pub fn show_products(sent: &mut SentTemplate, kind: &TemplateKind, products: &[Product]) {
    match (kind, &sent.special) {
        (TemplateKind::OrderDetails, None) => {
            sent.special = order_without_product().map(SentSpecial::Payment);
        }
        (TemplateKind::OrderStatus, None) => {
            sent.special = Some(SentSpecial::OrderStatus(order_status()));
        }
        _ => {}
    }
    let Some(first) = products.first() else {
        return;
    };
    let some = |most: usize| products.iter().take(most).cloned().collect();
    sent.special = match (kind, sent.special.take()) {
        (TemplateKind::Catalog, _) => Some(SentSpecial::Catalog {
            product: Some(first.clone()),
        }),
        (TemplateKind::OneProduct, _) => Some(SentSpecial::Product {
            product: first.clone(),
        }),
        (TemplateKind::SeveralProducts, _) => Some(SentSpecial::Products {
            sections: vec![ProductSection {
                title: String::new(),
                products: some(IN_A_LIST),
            }],
        }),
        (_, Some(SentSpecial::ProductCards { label, .. })) => Some(SentSpecial::ProductCards {
            products: some(ON_CARDS),
            label,
        }),
        (TemplateKind::CheckoutButton { .. }, _) => order_of(first).map(SentSpecial::Payment),
        (_, special) => special,
    };
}

/// An order of one product.
fn order_of(product: &Product) -> Option<Box<Payment>> {
    Some(order_with(OrderItem {
        code: Some(product.code.clone()),
        name: product.name.clone(),
        quantity: 1,
        price: product.price.clone()?,
        picture: product.picture.clone(),
    }))
}

/// An order of something that isn't in the catalog.
fn order_without_product() -> Option<Box<Payment>> {
    Some(order_with(OrderItem {
        code: None,
        name: String::new(),
        quantity: 1,
        price: Money::read(AMOUNT, CURRENCY)?,
        picture: None,
    }))
}

/// An order of one thing, with its tax and its delivery.
fn order_with(item: OrderItem) -> Box<Payment> {
    let price = item.price.clone();
    let sum = |units| Money::of(units, &price.currency).map_or(0, |money| money.amount);
    let (tax, delivery) = (sum(TAX), sum(DELIVERY));
    Box::new(Payment {
        order: ORDER.to_string(),
        text: String::new(),
        footer: String::new(),
        tax,
        delivery,
        discount: 0,
        total: Money {
            amount: price.amount + tax + delivery,
            currency: price.currency,
        },
        pay_before: None,
        through: String::new(),
        button: PayButton::default(),
        deliver_to: None,
        items: vec![item],
    })
}

/// How far that order is.
fn order_status() -> OrderStatus {
    OrderStatus {
        order: ORDER.to_string(),
        state: STATE,
        text: String::new(),
        footer: String::new(),
        reason: String::new(),
    }
}
