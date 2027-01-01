//! The fields of how the catalog is set up.

use blank_core::ListSummary;
use blank_protocol::whatsapp::{CatalogFrom, CatalogNumber, CatalogSetup, ProductColumns};
use blank_whatsapp::{CatalogColumns, SetCatalog};
use gpui::{App, Entity, FocusHandle, Focusable, SharedString, Window, prelude::*};

use super::choice::Choice;
use crate::whatsapp::parts::{Mistakes, Switch};

/// What a product has, each by the name its mistakes go by and with its label. The last two can
/// be left out.
pub const COLUMNS: [(&str, &str); 6] = [
    ("columns.name", "Name"),
    ("columns.price", "Price"),
    ("columns.picture", "Picture"),
    ("columns.code", "Code"),
    ("columns.description", "Description"),
    ("columns.stock", "In stock"),
];

/// What customers see in a chat with one number.
pub struct NumberSwitches {
    number: String,
    pub shows: Entity<Switch>,
    pub cart: Entity<Switch>,
}

/// The fields.
pub struct SetupFields {
    pub list: Entity<Choice>,
    pub orders: Entity<Choice>,
    /// One for each of [`COLUMNS`].
    pub columns: Vec<Entity<Choice>>,
    pub numbers: Vec<NumberSwitches>,
}

impl SetupFields {
    /// The fields with how the catalog stands now. Without a catalog the products come from the
    /// first list, and every one of `numbers` shows them.
    pub fn new(
        setup: Option<&CatalogSetup>,
        lists: &[ListSummary],
        numbers: &[String],
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let (list, columns) = match setup.map(|setup| &setup.products) {
            Some(CatalogFrom::List { list, columns, .. }) => (list.clone(), columns.clone()),
            Some(CatalogFrom::Meta { .. }) => Default::default(),
            None => {
                let first = lists.first().map(|list| list.id.clone());
                (first.unwrap_or_default(), ProductColumns::default())
            }
        };
        let orders = setup.and_then(|setup| setup.orders_go_to.clone());
        let ProductColumns {
            name,
            price,
            picture,
            code,
            description,
            in_stock,
        } = columns;
        let columns = [name, price, picture, code, description, in_stock];
        let all_on = || {
            let on = numbers.iter().map(|number| CatalogNumber {
                number: number.clone(),
                shows: true,
                cart: true,
                address: None,
            });
            on.collect()
        };
        let numbers = setup.map_or_else(all_on, |setup| setup.numbers.clone());
        let fields = Self {
            list: cx.new(|cx| Choice::new("A catalog you have at Meta", list, window, cx)),
            orders: cx
                .new(|cx| Choice::new("Only in the chat", orders.unwrap_or_default(), window, cx)),
            columns: columns
                .into_iter()
                .map(|column| {
                    cx.new(|cx| Choice::new("None", column.unwrap_or_default(), window, cx))
                })
                .collect(),
            numbers: numbers
                .into_iter()
                .map(|number| NumberSwitches {
                    number: number.number,
                    shows: cx.new(|cx| Switch::new(number.shows, cx)),
                    cart: cx.new(|cx| Switch::new(number.cart, cx)),
                })
                .collect(),
        };
        fields.offer_lists(lists, cx);
        fields
    }

    /// Offers the workspace's lists. Orders can't go where the products come from.
    pub fn offer_lists(&self, lists: &[ListSummary], cx: &mut App) {
        let choices = |without: &str| {
            let lists = lists.iter().filter(|list| list.id != without);
            lists
                .map(|list| (list.id.clone().into(), list.name.clone().into()))
                .collect::<Vec<(SharedString, SharedString)>>()
        };
        let products = self.list.read(cx).chosen().to_string();
        self.list.update(cx, |list, cx| list.offer(choices(""), cx));
        self.orders.update(cx, |orders, cx| {
            if orders.chosen() == products {
                orders.choose("", cx);
            }
            orders.offer(choices(&products), cx);
        });
    }

    /// Offers the columns of the list the products come from. A column it doesn't have is taken
    /// out of its field, and with `find` the one that is called like what the field is for takes
    /// its place.
    pub fn offer_columns(&self, columns: &[String], find: bool, cx: &mut App) {
        for (at, field) in self.columns.iter().enumerate() {
            let label = COLUMNS[at].1;
            let called = |name: &str| {
                let mut same = columns.iter();
                same.find(|column| column.eq_ignore_ascii_case(name))
            };
            field.update(cx, |field, cx| {
                let stays = columns.iter().any(|column| column == field.chosen());
                if !stays {
                    let found = find.then(|| called(label)).flatten();
                    // The first column is what names a row.
                    let first = (find && at == 0).then(|| columns.first()).flatten();
                    let found = found.or(first).cloned();
                    field.choose(found.unwrap_or_default(), cx);
                }
                let choices = columns.iter().map(|name| {
                    let name = SharedString::from(name.clone());
                    (name.clone(), name)
                });
                field.offer(choices.collect(), cx);
            });
        }
    }

    /// The products come from a catalog the business has at Meta.
    pub fn is_at_meta(&self, cx: &App) -> bool {
        self.list.read(cx).chosen().is_empty()
    }

    /// Whether anybody can fill a cart.
    pub fn has_cart(&self, cx: &App) -> bool {
        self.numbers.iter().any(|it| it.cart.read(cx).is_on())
    }

    /// What holds the keyboard in the field of this name.
    pub fn focus(&self, name: &str, cx: &App) -> Option<FocusHandle> {
        let mut columns = COLUMNS.iter().zip(&self.columns);
        let column = columns.find(|((field, _), _)| *field == name);
        column.map(|(_, field)| field.focus_handle(cx))
    }

    /// Marks the fields with a mistake red.
    pub fn mark(&self, mistakes: &Mistakes, cx: &mut App) {
        for ((name, _), field) in COLUMNS.iter().zip(&self.columns) {
            let bad = mistakes.is_bad(name);
            field.update(cx, |field, cx| field.set_bad(bad, cx));
        }
    }

    /// Closes the menu that is open. Returns whether there was one.
    pub fn close(&self, cx: &mut App) -> bool {
        let mut fields = [&self.list, &self.orders].into_iter().chain(&self.columns);
        fields.any(|field| field.update(cx, |field, cx| field.close(cx)))
    }

    /// How the catalog is to be set up.
    pub fn filled(&self, cx: &App) -> SetCatalog {
        let at_meta = self.is_at_meta(cx);
        let column = |at: usize| match at_meta {
            true => String::new(),
            false => self.columns[at].read(cx).chosen().to_string(),
        };
        let on = |switch: fn(&NumberSwitches) -> &Entity<Switch>| {
            let on = self.numbers.iter().filter(|it| switch(it).read(cx).is_on());
            Some(on.map(|it| it.number.clone()).collect())
        };
        let orders = self.orders.read(cx).chosen().to_string();
        SetCatalog {
            list: self.list.read(cx).chosen().to_string(),
            columns: CatalogColumns {
                name: column(0),
                price: column(1),
                picture: column(2),
                code: column(3),
                description: column(4),
                stock: column(5),
            },
            orders_go_to: (!orders.is_empty()).then_some(orders),
            show_on: on(|it| &it.shows),
            cart_on: on(|it| &it.cart),
        }
    }
}
