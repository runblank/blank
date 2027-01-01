//! The columns of the people of a list, and what stands in them.

use blank_core::ColumnKind;
use blank_protocol::whatsapp::{AudiencePerson, LeftOutWhy};
use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use gpui::{AnyElement, App, FontWeight, SharedString, div, prelude::*, px};

use super::filters::value_words;
use crate::whatsapp::{
    campaign_form::columns::{Column, Columns},
    parts::{ColumnWidth, TableColumn, found},
};

/// So many columns have room beside the name and the phone number without cutting a date.
const MOST_BESIDE: usize = 5;

/// The other columns that stand in the table: the first ones of the list that hold something.
fn beside(columns: &Columns) -> impl Iterator<Item = &Column> {
    let filled = columns.others().filter(|column| column.filled);
    filled.take(MOST_BESIDE)
}

/// The name and the phone number come first, then the other columns of the list.
pub fn table_columns(columns: &Columns) -> Vec<TableColumn> {
    let named = |column: &Column, width| {
        TableColumn::new(column.name.clone(), column.title.clone(), width).without_order()
    };
    let name = columns.name();
    let name = name.map(|column| named(column, ColumnWidth::Share(1.5)));
    let phone = columns.phone();
    let phone = phone.map(|column| named(column, ColumnWidth::Fixed(124.0)));
    let others = beside(columns).map(|column| named(column, ColumnWidth::Share(1.0)));
    name.into_iter().chain(phone).chain(others).collect()
}

/// Why somebody can't be ticked, beside their name.
fn why_not(why: LeftOutWhy) -> &'static str {
    match why {
        LeftOutWhy::AskedToStop => "Asked to stop",
        LeftOutWhy::UnitedStates => "US number",
        LeftOutWhy::NoPhone => "No phone number",
        LeftOutWhy::Twice => "Twice in the list",
        LeftOutWhy::Blocked => "Blocked",
        LeftOutWhy::NoValue => "Empty column",
    }
}

/// What a row holds in `column`, as a table writes it.
fn in_table(row: &AudiencePerson, column: &Column) -> SharedString {
    let mut values = row.values.iter();
    let value = values.find(|(name, _)| *name == column.name);
    let value = value.map_or("", |(_, value)| value);
    match column.kind {
        // `January 2, 2027` becomes `Jan 2, 2027`.
        ColumnKind::Date => match value.split_once(' ') {
            Some((month, rest)) => {
                let month: String = month.chars().take(3).collect();
                format!("{month} {rest}").into()
            }
            None => value.to_string().into(),
        },
        ColumnKind::Flag => value_words(value, column.kind),
        _ => value.to_string().into(),
    }
}

/// The cells of a row, one for each of the [`table_columns`], with the words searched for
/// marked in them.
pub fn cells(row: &AudiencePerson, columns: &Columns, search: &str, cx: &App) -> Vec<AnyElement> {
    let soft = cx.theme().colors.soft;
    // Where nothing stands at all, the column of the phone number says it.
    let no_number = row.left_out == Some(LeftOutWhy::NoPhone) && row.phone.trim().is_empty();
    let why = row.left_out.filter(|_| !no_number).map(why_not);
    let name = div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .font_weight(FontWeight::MEDIUM)
        .child(
            div()
                .min_w_0()
                .truncate()
                .child(found(row.person.clone(), search, cx)),
        )
        .children(why.map(|why| {
            div()
                .flex_none()
                .text_meta()
                .font_weight(FontWeight::NORMAL)
                .child(why)
        }));
    let phone = match no_number {
        true => div().child("No number"),
        false => div().truncate().child(found(row.phone.clone(), search, cx)),
    };
    let others = beside(columns).map(|column| {
        let words = found(in_table(row, column), search, cx);
        div().truncate().child(words)
    });
    let cells = [name, phone.text_color(soft)].into_iter().chain(others);
    cells.map(IntoElement::into_any_element).collect()
}
