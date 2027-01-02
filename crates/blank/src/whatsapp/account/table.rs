//! The numbers of the account as Meta sees them.

use blank_protocol::whatsapp::{AccountNumber, NumberState, Quality};
use blank_theme::ActiveTheme;
use blank_ui::{TextStyles, whatsapp::blue_tick};
use gpui::{AnyElement, App, Div, FontWeight, div, prelude::*, px};

use crate::whatsapp::parts::{StateMark, StateTone, written_phone};

/// How wide the columns are. The last one takes the rest, and in a narrow room all of them give
/// way, down to [`LEAST`].
const COLUMNS: [f32; 4] = [197.0, 155.0, 124.0, 130.0];
const LEAST: [f32; 4] = [108.0, 108.0, 74.0, 0.0];
const TITLES: [&str; 4] = ["Number", "State", "Quality", "Name customers see"];

const HEAD_HEIGHT: f32 = 26.0;
const ROW_HEIGHT: f32 = 46.0;

/// The table with a row for each number.
pub(super) fn table(numbers: &[AccountNumber], cx: &App) -> Div {
    let colors = cx.theme().colors;
    let titles = TITLES.map(|title| div().truncate().child(title).into_any_element());
    let head = line(HEAD_HEIGHT, titles, cx)
        .text_size(px(12.0))
        .text_color(colors.soft);
    let rows = numbers
        .iter()
        .map(|number| line(ROW_HEIGHT, cells(number, cx), cx).text_color(colors.ink));
    div()
        .flex()
        .flex_col()
        .text_body()
        .child(head)
        .children(rows)
}

/// Four cells beside each other, with a line above them.
fn line(height: f32, cells: [AnyElement; 4], cx: &App) -> Div {
    let cells = cells.into_iter().enumerate().map(|(at, cell)| {
        let room = div().flex_shrink(1.0).flex_basis(px(COLUMNS[at]));
        let room = room.min_w(px(LEAST[at]));
        let last = at + 1 == COLUMNS.len();
        room.flex_grow(if last { 1.0 } else { 0.0 })
            .when(!last, |this| this.pr(px(10.0)))
            .child(cell)
    });
    div()
        .flex()
        .items_center()
        .h(px(height))
        .border_t_1()
        .border_color(cx.theme().colors.line)
        .children(cells)
}

fn cells(row: &AccountNumber, cx: &App) -> [AnyElement; 4] {
    let number = &row.number;
    let name = div()
        .flex()
        .items_center()
        .gap(px(5.0))
        .font_weight(FontWeight::MEDIUM)
        .child(div().truncate().child(number.name.clone()))
        .children(number.blue_tick.then(|| blue_tick(px(15.0))));
    let phone = div()
        .truncate()
        .text_size(px(12.0))
        .line_height(px(16.0))
        .text_color(cx.theme().colors.soft)
        .child(written_phone(&number.phone));
    let (tone, state) = match number.state {
        NumberState::Working => (StateTone::Good, "Connected"),
        NumberState::Disconnected => (StateTone::Bad, "Disconnected"),
        NumberState::Stopped | NumberState::Locked => (StateTone::Bad, "Stopped"),
    };
    let quality = row.quality.map(|quality| {
        let (tone, word) = match quality {
            Quality::High => (StateTone::Good, "High"),
            Quality::Medium => (StateTone::Attention, "Medium"),
            Quality::Low => (StateTone::Bad, "Low"),
        };
        StateMark::new(tone, word)
    });
    let shown = match &row.shown_name {
        Some(name) => div().truncate().child(name.clone()).into_any_element(),
        None => StateMark::new(StateTone::Waits, "In review").into_any_element(),
    };
    [
        div().child(name).child(phone).into_any_element(),
        StateMark::new(tone, state).into_any_element(),
        div().children(quality).into_any_element(),
        shown,
    ]
}
