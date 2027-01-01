//! The columns of the list of campaigns, and what stands in them.

use blank_protocol::whatsapp::CampaignLine;
use blank_theme::ActiveTheme;
use gpui::{AnyElement, App, Div, FontWeight, div, prelude::*};

use super::list::CampaignList;
use crate::whatsapp::parts::{ColumnWidth, TableColumn, When};

/// The columns of the list.
pub(super) fn columns() -> Vec<TableColumn> {
    use ColumnWidth::{Fixed, Share};
    vec![
        TableColumn::new("name", "Campaign", Share(1.05)),
        TableColumn::new("template", "Template", Share(1.0)),
        TableColumn::new("list", "Audience", Fixed(74.0)),
        TableColumn::new("number", "From", Fixed(52.0)),
        TableColumn::new("goes_out_at", "Date", Fixed(88.0)).number(),
    ]
}

impl CampaignList {
    /// The cells of a row, one for each of the [`columns`].
    pub(super) fn cells(&self, row: usize, cx: &App) -> Vec<AnyElement> {
        let Some(line) = self.rows.get(row) else {
            return Vec::new();
        };
        let columns = columns();
        let cells = columns
            .iter()
            .map(|column| self.cell(&column.key, line, cx));
        cells.map(Div::into_any_element).collect()
    }

    fn cell(&self, key: &str, line: &CampaignLine, cx: &App) -> Div {
        let colors = cx.theme().colors;
        match key {
            "name" => div()
                .truncate()
                .font_weight(FontWeight(600.0))
                .child(line.name.clone()),
            "template" => {
                let template = line.template.as_ref().map(|template| template.name.clone());
                div()
                    .truncate()
                    .text_color(colors.soft)
                    .child(template.unwrap_or_default())
            }
            "list" => div()
                .truncate()
                .child(line.audience.clone().unwrap_or_default()),
            "number" => div().truncate().child(line.number.clone()),
            _ => {
                let at = line.at.map(|at| When::at(at).date());
                div().text_color(colors.soft).child(at.unwrap_or_default())
            }
        }
    }
}
