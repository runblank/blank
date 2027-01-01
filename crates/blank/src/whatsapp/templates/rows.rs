//! The columns of the list of templates, and what stands in them.

use blank_theme::ActiveTheme;
use gpui::{AnyElement, App, Div, FontWeight, SharedString, div, prelude::*};

use super::list::TemplateList;
use crate::whatsapp::parts::{ColumnWidth, TableColumn, When};

/// The columns.
pub(super) fn columns() -> Vec<TableColumn> {
    use ColumnWidth::{Fixed, Share};
    let edited = TableColumn::new("edited_at", "Last edited", Fixed(88.0)).number();
    let category = TableColumn::new("category", "Category", Fixed(88.0));
    let language = TableColumn::new("language", "Language", Fixed(58.0));
    vec![
        TableColumn::new("name", "Template name", Fixed(250.0)),
        TableColumn::new("text", "Message", Share(1.0)),
        category,
        language,
        edited,
    ]
}

impl TemplateList {
    /// The cells of a row, one for each of the [`columns`].
    pub(super) fn cells(&self, row: usize, cx: &App) -> Vec<AnyElement> {
        let Some(line) = self.rows.get(row) else {
            return Vec::new();
        };
        let soft = cx.theme().colors.soft;
        let quiet = move |words: String| div().text_color(soft).child(words);
        let name = div()
            .truncate()
            .font_weight(FontWeight(550.0))
            .child(line.name.clone());
        let edited = quiet(When::at(line.edited_at).date());
        let category = div().child(line.category.name());
        let language = div().child(SharedString::from(line.language.clone()));
        let text = div().truncate().text_color(soft);
        let text = text.child(in_one_line(&line.text));
        let cells = vec![name, text, category, language, edited];
        cells.into_iter().map(Div::into_any_element).collect()
    }
}

/// A message without its line breaks and the signs for bold words.
fn in_one_line(text: &str) -> String {
    let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    lines.collect::<Vec<_>>().join(" ").replace('*', "")
}
