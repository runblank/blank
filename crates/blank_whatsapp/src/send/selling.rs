//! Messages that sell: products of the catalog, an order to pay, and how far it is.

use serde_json::{Value, json};

use crate::{
    Content, Header, OrderItem, OrderState, OrderStatus, PayButton, Payment, Product,
    rules::selling::MOST_BY_UPI,
};

use super::{
    MetaIds,
    interactive::{under, with},
};

/// Meta only takes rupees, and wants to hear how many of its smallest unit make one.
const OFFSET: i64 = 100;

/// What goes under `interactive`. Nothing when it is no such message or an id is missing.
pub(super) fn selling(content: &Content, ids: &MetaIds) -> Option<Value> {
    Some(match content {
        Content::Product {
            product,
            text,
            footer,
        } => with("product", text, footer, of_catalog(product, ids)?),
        Content::Products {
            header,
            text,
            footer,
            sections,
        } => {
            let sections: Vec<Value> = sections
                .iter()
                .map(|section| product_section(&section.title, &section.products))
                .collect();
            let action = json!({ "catalog_id": ids.catalog.as_ref()?, "sections": sections });
            let header = Header::Text {
                text: header.clone(),
            };
            under(with("product_list", text, footer, action), &header, ids)?
        }
        Content::ProductCards { text, products } => {
            let cards = products.iter().enumerate().map(|(place, product)| {
                let action = of_catalog(product, ids)?;
                Some(json!({ "card_index": place, "type": "product", "action": action }))
            });
            let cards: Vec<Value> = cards.collect::<Option<_>>()?;
            with("carousel", text, "", json!({ "cards": cards }))
        }
        Content::Catalog {
            text,
            footer,
            product,
            ..
        } => {
            let mut action = json!({ "name": "catalog_message" });
            if let Some(product) = product {
                let picture = json!({ "thumbnail_product_retailer_id": product.code });
                action["parameters"] = picture;
            }
            with("catalog_message", text, footer, action)
        }
        Content::Payment(payment) => {
            let action = json!({
                "name": "review_and_pay",
                "parameters": order_to_pay(payment, ids)?,
            });
            with("order_details", &payment.text, &payment.footer, action)
        }
        Content::OrderStatus(status) => {
            let action = json!({ "name": "review_order", "parameters": order_status(status, ids) });
            with("order_status", &status.text, &status.footer, action)
        }
        _ => return None,
    })
}

/// One product by its code, which is what Meta calls its retailer id.
pub(super) fn of_catalog(product: &Product, ids: &MetaIds) -> Option<Value> {
    let catalog = ids.catalog.as_ref()?;
    Some(json!({ "catalog_id": catalog, "product_retailer_id": product.code }))
}

pub(super) fn product_section(title: &str, products: &[Product]) -> Value {
    let products = products.iter();
    let codes = products.map(|product| json!({ "product_retailer_id": product.code }));
    let mut all = json!({ "product_items": codes.collect::<Vec<_>>() });
    if !title.trim().is_empty() {
        all["title"] = title.into();
    }
    all
}

/// An order that can be paid in the chat.
pub(super) fn order_to_pay(payment: &Payment, ids: &MetaIds) -> Option<Value> {
    let amount = |value: i64| json!({ "value": value, "offset": OFFSET });
    let one = |item: &OrderItem| {
        let mut all = json!({
            "name": item.name,
            "amount": amount(item.price.amount),
            "quantity": item.quantity,
        });
        if let Some(code) = item.code.as_ref().filter(|_| ids.catalog.is_some()) {
            all["retailer_id"] = code.as_str().into();
        }
        all
    };
    let items = payment.items.iter();
    let subtotal: i64 = items
        .clone()
        .map(|item| item.price.amount.saturating_mul(item.quantity.into()))
        .sum();
    let mut order = json!({
        "status": "pending",
        "items": items.map(one).collect::<Vec<_>>(),
        "subtotal": amount(subtotal),
        "tax": amount(payment.tax),
    });
    for (key, value) in [
        ("shipping", payment.delivery),
        ("discount", payment.discount),
    ] {
        if value > 0 {
            order[key] = amount(value);
        }
    }
    // With it, Meta doesn't ask who brought the goods into the country, also not for products
    // that aren't in the catalog.
    if let Some(catalog) = &ids.catalog {
        order["catalog_id"] = catalog.as_str().into();
    }
    if payment.button == PayButton::PayNow {
        order["type"] = "quick_pay".into();
    }
    if let Some(until) = payment.pay_before {
        order["expiration"] = json!({ "timestamp": until.to_string() });
    }
    let goods = match payment.deliver_to {
        Some(_) => "physical-goods",
        None => "digital-goods",
    };
    let mut all = json!({
        "reference_id": reference(&payment.order, ids),
        "type": goods,
        "currency": payment.total.currency,
        "total_amount": amount(payment.total.amount),
        "order": order,
    });
    if let Some(to) = &payment.deliver_to {
        all["beneficiaries"] = json!([{
            "name": to.name,
            "address_line1": to.address,
            "city": to.city,
            "state": to.state,
            "country": "India",
            "postal_code": to.pin,
        }]);
    }
    match &ids.paid_through {
        Some(company) => {
            let mut account = json!({ "type": company, "configuration_name": payment.through });
            if payment.total.amount > MOST_BY_UPI {
                // UPI apps don't take that much at once. The company's own page does.
                account["enabled_payment_options"] = json!(["web"]);
            }
            let through = json!({ "type": "payment_gateway", "payment_gateway": account });
            all["payment_settings"] = json!([through]);
        }
        None => {
            all["payment_type"] = "upi".into();
            all["payment_configuration"] = payment.through.as_str().into();
        }
    }
    Some(all)
}

/// What Meta knows an order by.
fn reference<'a>(order: &'a str, ids: &'a MetaIds) -> &'a str {
    ids.order.as_deref().unwrap_or(order)
}

pub(super) fn order_status(status: &OrderStatus, ids: &MetaIds) -> Value {
    let state = match status.state {
        OrderState::Processing => "processing",
        OrderState::PartiallyShipped => "partially_shipped",
        OrderState::Shipped => "shipped",
        OrderState::Completed => "completed",
        OrderState::Canceled => "canceled",
    };
    let mut order = json!({ "status": state });
    if !status.reason.trim().is_empty() {
        order["description"] = status.reason.as_str().into();
    }
    json!({ "reference_id": reference(&status.order, ids), "order": order })
}
