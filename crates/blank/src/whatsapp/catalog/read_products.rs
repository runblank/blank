//! Reading some products of the catalog by their codes.

use blank_core::{Filter, ListQuery};
use blank_protocol::{
    call,
    whatsapp::{ListOf, ProductLine},
};
use gpui::{Context, Task};

use crate::whatsapp::{Frame, parts::ask};

/// Reads the products with these codes, in no order. `then` hears those there still are, as
/// long as the task is kept.
pub fn read_products<V: 'static>(
    frame: &Frame,
    codes: Vec<String>,
    cx: &mut Context<V>,
    then: impl FnOnce(&mut V, Vec<ProductLine>, &mut Context<V>) + 'static,
) -> Option<Task<()>> {
    let count = codes.len() as u64;
    let with_codes = Filter {
        column: "code".to_string(),
        keep: codes,
        from: None,
        to: None,
    };
    let asked = ListOf {
        find: ListQuery {
            sort: None,
            search: None,
            filters: vec![with_codes],
        },
        from: 0,
        count,
    };
    ask::<call::WhatsAppCatalog, _>(frame, asked, cx, |this, read, cx| {
        then(this, read.rows, cx);
    })
}
