//! The columns of the list of campaigns, and what stands in them.

use blank_protocol::whatsapp::{CampaignLine, CampaignState, CampaignTab};
use blank_theme::ActiveTheme;
use gpui::{AnyElement, App, Div, FontWeight, div, prelude::*};

use super::list::CampaignList;
use crate::whatsapp::parts::{
    ColumnWidth, StateMark, StateTone, TableColumn, When, amount::count, found,
};

/// The narrowest the name of a campaign gets.
const NAME: f32 = 180.0;

/// The columns of a tab. With a side panel beside the list there is only room for some, and in
/// a narrow room the template goes first, then the number it is sent from.
pub(super) fn columns(tab: CampaignTab, beside: bool) -> Vec<TableColumn> {
    use ColumnWidth::{Fixed, Share};
    let number =
        |key: &'static str, title, width| TableColumn::new(key, title, Fixed(width)).number();
    let figures = [
        number("read", "Read", if beside { 38.0 } else { 44.0 }).goes(6),
        number("replied", "Replied", if beside { 54.0 } else { 52.0 }).goes(7),
        number("failed", "Failed", if beside { 42.0 } else { 44.0 }).goes(8),
        number("goes_out_at", "Date", 88.0).goes(9),
    ];
    let name = |share| TableColumn::new("name", "Campaign", Share(share)).at_least(NAME);
    if beside {
        let mut columns = vec![
            name(1.0),
            TableColumn::new("state", "Status", Fixed(96.0)).goes(10),
        ];
        columns.extend(figures);
        return columns;
    }
    let all = matches!(tab, CampaignTab::All | CampaignTab::Sent);
    let (share, list, from) = if all {
        (1.05, 74.0, 52.0)
    } else {
        (1.1, 110.0, 90.0)
    };
    let mut columns = vec![
        name(share),
        TableColumn::new("template", "Template", Share(1.0))
            .at_least(90.0)
            .goes(1),
        TableColumn::new("list", "Audience", Fixed(list)).goes(4),
        TableColumn::new("number", "From", Fixed(from)).goes(2),
    ];
    if all {
        columns.extend([
            TableColumn::new("state", "Status", Fixed(90.0)),
            number("sent", "Sent", 48.0).goes(5),
            number("delivered", "Delivered", 62.0).goes(3),
        ]);
        columns.extend(figures);
        return columns;
    }
    columns.push(number("people", "People", 70.0));
    if tab == CampaignTab::Scheduled {
        // The next one to go out comes first.
        let sends = TableColumn::new("goes_out_at", "Sends on", Fixed(172.0));
        columns.push(sends.at_right());
    }
    columns
}

/// How a campaign stands, as a mark.
pub(super) fn state_mark(line: &CampaignLine) -> StateMark {
    let (tone, word) = match line.state {
        CampaignState::Sending if line.is_slow => (StateTone::Attention, "Sending slowly"),
        CampaignState::Stopped if line.by_meta => (StateTone::Bad, "Not sending"),
        CampaignState::Finished if line.by_meta => (StateTone::Good, "Finished"),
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
        let columns = columns(self.tab, self.beside.is_some());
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
            "state" => div().flex().child(state_mark(line)),
            "people" => div().child(count(line.people)),
            "sent" => div().child(figure(line.sent)),
            "delivered" => div().child(figure(line.delivered)),
            "read" => div().child(figure(line.read)),
            "replied" => div().child(figure(line.replied)),
            "failed" => div()
                .when(line.failed > 0, |this| this.text_color(colors.bad))
                .child(figure(line.failed)),
            _ => {
                let at = line.at.map(When::at);
                if self.tab == CampaignTab::Scheduled {
                    return div().child(at.map(When::date_and_time).unwrap_or_default());
                }
                div()
                    .text_color(colors.soft)
                    .child(at.map(When::date).unwrap_or_default())
            }
        }
    }
}
