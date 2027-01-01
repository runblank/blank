//! Reading some products of the catalog.

use blank_core::{Filter, ListQuery, SortBy};
use blank_protocol::{
    call,
    whatsapp::{ListOf, Listed, ProductLine},
};
use blank_whatsapp::Product;
use gpui::{Context, Task};

use crate::whatsapp::{Frame, parts::ask};

/// A product as a message or a phone shows it.
pub fn shown(line: &ProductLine) -> Product {
    Product {
        code: line.code.clone(),
        name: line.name.clone(),
        price: line.price.clone(),
        description: line.description.clone(),
        picture: line.picture.clone(),
    }
}

/// Whether there is none of it left, as far as the workspace's list says.
pub fn is_sold_out(line: &ProductLine) -> bool {
    line.in_stock.is_some_and(|left| left <= 0)
}

fn only(column: &str, keep: Vec<String>) -> Filter {
    Filter {
        column: column.to_string(),
        keep,
        from: None,
        to: None,
    }
}

/// Reads the products with these codes, in no order. `then` hears those there still are, as
/// long as the task is kept.
pub fn read_products<V: 'static>(
    frame: &Frame,
    codes: Vec<String>,
    cx: &mut Context<V>,
    then: impl FnOnce(&mut V, Vec<ProductLine>, &mut Context<V>) + 'static,
) -> Option<Task<()>> {
    let asked = ListOf {
        count: codes.len() as u64,
        find: ListQuery {
            filters: vec![only("code", codes)],
            ..ListQuery::default()
        },
        from: 0,
    };
    ask::<call::WhatsAppCatalog, _>(frame, asked, cx, |this, read, cx| {
        then(this, read.rows, cx);
    })
}

/// Reads the first products that people see, by their codes, and how many there are. `then`
/// hears them as long as the task is kept.
pub fn read_first<V: 'static>(
    frame: &Frame,
    count: u64,
    cx: &mut Context<V>,
    then: impl FnOnce(&mut V, Listed<ProductLine>, &mut Context<V>) + 'static,
) -> Option<Task<()>> {
    ask::<call::WhatsAppCatalog, _>(frame, first_products(count), cx, then)
}

/// Asks for the first products that people see, by their codes.
pub fn first_products(count: u64) -> ListOf {
    ListOf {
        find: ListQuery {
            sort: Some(SortBy {
                column: "code".to_string(),
                descending: false,
            }),
            search: None,
            filters: vec![only("state", vec!["shown".to_string()])],
        },
        from: 0,
        count,
    }
}
