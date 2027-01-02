//! What stands in the lists of links and of ad greetings.

use blank_protocol::{
    call::{self, Method},
    whatsapp::{AdGreeting, LinkLine, ListName, ListOf, Listed, Opens},
};
use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use gpui::{AnyElement, App, Div, IntoElement, SharedString, div, prelude::*};

use super::finder::Finding;
use crate::{
    list_choices::grouped,
    whatsapp::{
        Place,
        parts::{
            ColumnWidth::{Fixed, Share},
            Filter, StateMark, StateTone, TableColumn, When, found,
        },
    },
};

/// What one list of the tab holds.
pub trait Kept: 'static {
    type Row: Send + 'static;
    /// The call that reads it.
    type Call: Method<Params = ListOf, Answer = Listed<Self::Row>>;
    /// What is said when there is nothing.
    const EMPTY: &'static str;

    /// The columns, with fewer of them `beside` a side panel.
    fn columns(beside: bool) -> Vec<TableColumn>;

    /// The column the rows are in order of at first, and whether it falls.
    fn order() -> Option<(&'static str, bool)> {
        None
    }

    /// What it can be searched and filtered by.
    fn finding() -> Option<Finding> {
        None
    }

    fn name(row: &Self::Row) -> &str;

    /// The side panel of the row with this name.
    fn panel(name: String) -> Place;

    /// What stands in a row, with the words that are searched marked.
    fn cells(row: &Self::Row, beside: bool, searched: &str, cx: &App) -> Vec<AnyElement>;
}

/// The links with their codes.
pub struct Links;

impl Kept for Links {
    type Row = LinkLine;
    type Call = call::WhatsAppLinks;
    const EMPTY: &'static str = "Nothing found.";

    fn columns(beside: bool) -> Vec<TableColumn> {
        let message = TableColumn::new("text", "First message", Share(1.4))
            .at_least(120.0)
            .goes(1);
        let columns = [
            Some(TableColumn::new("name", "Name", Share(1.0)).at_least(150.0)),
            (!beside).then_some(message),
            Some(TableColumn::new("kind", "Opens", Fixed(62.0)).goes(4)),
            Some(TableColumn::new("number", "Number", Fixed(76.0)).goes(2)),
            Some(
                TableColumn::new("edited_at", "Last edited", Fixed(112.0))
                    .number()
                    .goes(3),
            ),
        ];
        columns.into_iter().flatten().collect()
    }

    fn order() -> Option<(&'static str, bool)> {
        Some(("edited_at", true))
    }

    fn finding() -> Option<Finding> {
        Some(Finding {
            list: ListName::Links,
            hint: "Search links",
            filters: vec![
                Filter::values("kind", "Opens"),
                Filter::values("number", "Number"),
            ],
            value: |value| match value {
                "chat" => "Chat".into(),
                "call" => "Call".into(),
                number => SharedString::from(number.to_string()),
            },
            count: |all| match all {
                1 => "1 link".to_string(),
                all => format!("{} links", grouped(all)),
            },
        })
    }

    fn name(row: &LinkLine) -> &str {
        &row.name
    }

    fn panel(name: String) -> Place {
        Place::Link { name }
    }

    fn cells(row: &LinkLine, beside: bool, searched: &str, cx: &App) -> Vec<AnyElement> {
        let soft = cx.theme().colors.soft;
        let opens = match row.opens {
            Opens::Chat => "Chat",
            Opens::Call => "Call",
        };
        let message = in_one_line(&row.text);
        let message = line().text_color(soft).child(found(message, searched, cx));
        let cells = [
            Some(line().text_name().child(found(&row.name, searched, cx))),
            (!beside).then_some(message),
            Some(line().child(opens)),
            Some(line().child(row.number.clone())),
            Some(edited(row.edited_at, cx)),
        ];
        let cells = cells.into_iter().flatten();
        cells.map(Div::into_any_element).collect()
    }
}

/// The greetings for ads that open a chat.
pub struct Greetings;

impl Kept for Greetings {
    type Row = AdGreeting;
    type Call = call::WhatsAppAdGreetings;
    const EMPTY: &'static str = "No greetings yet.";

    fn columns(beside: bool) -> Vec<TableColumn> {
        let name = if beside { Share(1.0) } else { Fixed(240.0) };
        let columns = [
            Some(TableColumn::new("name", "Name", name).at_least(150.0)),
            (!beside).then(|| {
                TableColumn::new("text", "Greeting", Share(1.0))
                    .at_least(120.0)
                    .goes(1)
            }),
            Some(TableColumn::new("ad", "Ad", Fixed(84.0)).goes(3)),
            Some(
                TableColumn::new("edited_at", "Last edited", Fixed(92.0))
                    .at_right()
                    .goes(2),
            ),
        ];
        let columns = columns.into_iter().flatten();
        columns.map(TableColumn::without_order).collect()
    }

    fn name(row: &AdGreeting) -> &str {
        &row.name
    }

    fn panel(name: String) -> Place {
        Place::Greeting { name }
    }

    fn cells(row: &AdGreeting, beside: bool, _searched: &str, cx: &App) -> Vec<AnyElement> {
        let greeting = line().text_color(cx.theme().colors.soft);
        let ad = match row.ad_running {
            true => StateMark::new(StateTone::Good, "Running"),
            false => StateMark::new(StateTone::Still, "None"),
        };
        let cells = [
            Some(line().text_name().child(row.name.clone())),
            (!beside).then(|| greeting.child(in_one_line(&row.text))),
            Some(div().child(ad)),
            Some(edited(row.edited_at, cx)),
        ];
        let cells = cells.into_iter().flatten();
        cells.map(Div::into_any_element).collect()
    }
}

/// What a cell holds, in one line.
pub fn line() -> Div {
    div().truncate()
}

/// The lines of a message after each other.
pub fn in_one_line(message: &str) -> String {
    message.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The day something was changed last.
pub fn edited(at: i64, cx: &App) -> Div {
    let day = When::at(at).date();
    div().text_color(cx.theme().colors.soft).child(day)
}
