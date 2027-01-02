//! The columns of the list of products, and what stands in a row.

use blank_protocol::whatsapp::{ProductLine, ProductState};
use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use blank_whatsapp::Money;
use gpui::{AnyElement, App, Div, Entity, SharedString, div, prelude::*};

use super::picture::{SMALL, row_picture};
use crate::whatsapp::{
    chats::Files,
    parts::{
        ColumnWidth::{Fixed, Share},
        StateMark, StateTone, TableColumn, When,
        amount::{count, money},
        found,
    },
};

/// The words for a product that there is no more of.
pub const SOLD_OUT: &str = "Sold out";

/// The columns, with fewer of them `beside` a side panel.
pub fn columns(beside: bool) -> Vec<TableColumn> {
    let (price, stock, state) = match beside {
        true => (84.0, 78.0, 104.0),
        false => (92.0, 84.0, 110.0),
    };
    let changed = TableColumn::new("changed_at", "Last changed", Fixed(104.0))
        .number()
        .goes(2);
    let columns = [
        Some(TableColumn::new("picture", "", Fixed(SMALL)).without_order()),
        Some(TableColumn::new("name", "Product", Share(1.0)).at_least(180.0)),
        (!beside).then(|| TableColumn::new("code", "Code", Fixed(92.0)).goes(1)),
        Some(
            TableColumn::new("price", "Price", Fixed(price))
                .at_right()
                .goes(5),
        ),
        Some(
            TableColumn::new("in_stock", "In stock", Fixed(stock))
                .at_right()
                .goes(3),
        ),
        Some(TableColumn::new("state", "Status", Fixed(state)).goes(4)),
        (!beside).then_some(changed),
    ];
    columns.into_iter().flatten().collect()
}

/// What stands in the row of a product, with the words that are searched marked.
pub fn cells(
    product: &ProductLine,
    beside: bool,
    searched: &str,
    files: &Entity<Files>,
    cx: &App,
) -> Vec<AnyElement> {
    let soft = cx.theme().colors.soft;
    let line = || div().truncate();
    let price = product.price.as_ref().map(price).unwrap_or_default();
    let changed = When::at(product.changed_at).date();
    let code = line().text_color(soft);
    let code = code.child(found(product.code.clone(), searched, cx));
    let cells = [
        Some(row_picture(files, product.picture.as_ref(), cx)),
        Some(
            line()
                .text_name()
                .child(found(product.name.clone(), searched, cx)),
        ),
        (!beside).then_some(code),
        Some(line().child(price)),
        Some(stock(product.in_stock, cx)),
        Some(div().child(state_mark(product.state))),
        (!beside).then(|| line().text_color(soft).child(changed)),
    ];
    let cells = cells.into_iter().flatten();
    cells.map(Div::into_any_element).collect()
}

/// What a product costs.
pub fn price(price: &Money) -> SharedString {
    money(price.amount, &price.currency).into()
}

/// How many there are, when the workspace's list says so.
pub fn stock(in_stock: Option<i64>, cx: &App) -> Div {
    match in_stock {
        Some(1..) => div().child(count(in_stock.unwrap_or_default().unsigned_abs())),
        Some(_) => div().text_color(cx.theme().colors.bad).child(SOLD_OUT),
        None => div(),
    }
}

/// What Meta says about a product.
pub fn state_mark(state: ProductState) -> StateMark {
    let tone = match state {
        ProductState::Shown => StateTone::Good,
        ProductState::InReview => StateTone::Waits,
        ProductState::Rejected => StateTone::Bad,
        ProductState::NotSent => StateTone::Still,
    };
    StateMark::new(tone, state_word(state))
}

pub fn state_word(state: ProductState) -> &'static str {
    match state {
        ProductState::Shown => "Approved",
        ProductState::InReview => "In review",
        ProductState::Rejected => "Rejected",
        ProductState::NotSent => "Not sent",
    }
}

/// The words for a value of a filter over the products.
pub fn filter_words(value: &str) -> SharedString {
    match value {
        "shown" => state_word(ProductState::Shown).into(),
        "in review" => state_word(ProductState::InReview).into(),
        "rejected" => state_word(ProductState::Rejected).into(),
        NOT_SENT => state_word(ProductState::NotSent).into(),
        NONE_LEFT => SOLD_OUT.into(),
        SOME_LEFT => "In stock".into(),
        other => other.to_string().into(),
    }
}

/// How the filter over the state names the products that Meta doesn't have.
pub const NOT_SENT: &str = "not sent";

/// How the filter over how many there are names the products of which some are left, and none.
pub const SOME_LEFT: &str = "in stock";
pub const NONE_LEFT: &str = "sold out";
