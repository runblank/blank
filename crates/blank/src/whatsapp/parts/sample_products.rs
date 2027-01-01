//! Products of the catalog in a template that nobody has chosen products for yet.

use blank_whatsapp::{
    Money, OrderItem, PayButton, Payment, Product, ProductSection, SentSpecial, SentTemplate,
    TemplateKind,
};

/// How many products a list and the cards to slide through show.
pub const IN_A_LIST: usize = 6;
pub const ON_CARDS: usize = 3;

/// The order behind a button that buys a product: its number, its tax and its delivery.
const ORDER: &str = "1081";
const TAX: f64 = 2412.0;
const DELIVERY: f64 = 600.0;

/// Shows the first of `products` where a template of this kind shows some.
pub fn show_products(sent: &mut SentTemplate, kind: &TemplateKind, products: &[Product]) {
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
    let price = product.price.clone()?;
    let sum = |units| Money::of(units, &price.currency).map_or(0, |money| money.amount);
    let (tax, delivery) = (sum(TAX), sum(DELIVERY));
    Some(Box::new(Payment {
        order: ORDER.to_string(),
        text: String::new(),
        footer: String::new(),
        tax,
        delivery,
        discount: 0,
        total: Money {
            amount: price.amount + tax + delivery,
            currency: price.currency.clone(),
        },
        pay_before: None,
        through: String::new(),
        button: PayButton::default(),
        deliver_to: None,
        items: vec![OrderItem {
            code: Some(product.code.clone()),
            name: product.name.clone(),
            quantity: 1,
            price,
            picture: product.picture.clone(),
        }],
    }))
}
