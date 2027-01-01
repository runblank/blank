//! The columns of the list of campaigns, and what stands in them.

use blank_protocol::whatsapp::{CampaignLine, CampaignState};
use blank_theme::ActiveTheme;
use gpui::{AnyElement, App, Div, FontWeight, div, prelude::*};

use super::list::CampaignList;
use crate::whatsapp::parts::{
    ColumnWidth, StateMark, StateTone, TableColumn, When, amount::count, found,
};

/// The columns of the list.
pub(super) fn columns() -> Vec<TableColumn> {
    use ColumnWidth::{Fixed, Share};
    let number =
        |key: &'static str, title, width| TableColumn::new(key, title, Fixed(width)).number();
    vec![
        TableColumn::new("name", "Campaign", Share(1.05)),
        TableColumn::new("template", "Template", Share(1.0)),
        TableColumn::new("list", "Audience", Fixed(74.0)),
        TableColumn::new("number", "From", Fixed(52.0)),
        TableColumn::new("state", "Status", Fixed(90.0)),
        number("sent", "Sent", 48.0),
        number("delivered", "Delivered", 62.0),
        number("read", "Read", 44.0),
        number("replied", "Replied", 52.0),
        number("failed", "Failed", 44.0),
        number("goes_out_at", "Date", 88.0),
    ]
}

/// How a campaign stands, as a mark.
pub(super) fn state_mark(state: CampaignState) -> StateMark {
    let (tone, word) = match state {
        CampaignState::Draft => (StateTone::Still, "Draft"),
        CampaignState::Scheduled => (StateTone::Waits, "Scheduled"),
        CampaignState::Sending | CampaignState::Held => (StateTone::Underway, "Sending"),
        CampaignState::Stopped => (StateTone::Bad, "Stopped"),
        CampaignState::Paused => (StateTone::Still, "Paused"),
        CampaignState::Finished => (StateTone::Good, "Sent"),
        CampaignState::InReview => (StateTone::Waits, "In review"),
        CampaignState::Rejected => (StateTone::Bad, "Rejected"),
    };
    StateMark::new(tone, word)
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
        let search = self.find.read(cx).words(cx);
        // Nothing is counted before the first message went out.
        let figure = |number: u64| match line.sent {
            0 => String::new(),
            _ => count(number),
        };
        match key {
            "name" => div().truncate().font_weight(FontWeight(600.0)).child(found(
                line.name.clone(),
                search,
                cx,
            )),
            "template" => {
                let template = line.template.as_ref().map(|template| template.name.clone());
                div().truncate().text_color(colors.soft).child(found(
                    template.unwrap_or_default(),
                    search,
                    cx,
                ))
            }
            "list" => div()
                .truncate()
                .child(line.audience.clone().unwrap_or_default()),
            "number" => div().truncate().child(line.number.clone()),
            "state" => div().flex().child(state_mark(line.state)),
            "sent" => div().child(figure(line.sent)),
            "delivered" => div().child(figure(line.delivered)),
            "read" => div().child(figure(line.read)),
            "replied" => div().child(figure(line.replied)),
            "failed" => div()
                .when(line.failed > 0, |this| this.text_color(colors.bad))
                .child(figure(line.failed)),
            _ => {
                let at = line.at.map(|at| When::at(at).date());
                div().text_color(colors.soft).child(at.unwrap_or_default())
            }
        }
    }
}
