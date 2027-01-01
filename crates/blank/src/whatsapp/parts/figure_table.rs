//! A small table of figures that is shown whole, such as what each number sent.

use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use gpui::{
    App, Div, IntoElement, Pixels, RenderOnce, SharedString, Window, div, prelude::*, px, relative,
};

/// The height of the line with the names of the columns, and of a row.
const HEADS: f32 = 26.0;
const ROW: f32 = 32.0;

/// The room behind every column but the last.
const BEHIND: f32 = 10.0;

/// A table whose first column says what the figures at the right of it are of. It fills its
/// width, and each column gets as much of it as its longest words need beside the others.
#[derive(IntoElement)]
pub struct FigureTable {
    heads: Vec<SharedString>,
    rows: Vec<Vec<SharedString>>,
}

impl FigureTable {
    pub fn new(heads: impl IntoIterator<Item = &'static str>) -> Self {
        Self {
            heads: heads.into_iter().map(SharedString::from).collect(),
            rows: Vec::new(),
        }
    }

    /// Adds a row with a figure for each column.
    pub fn row(mut self, cells: impl IntoIterator<Item = String>) -> Self {
        self.rows
            .push(cells.into_iter().map(SharedString::from).collect());
        self
    }

    /// The part of the width that each column gets.
    fn shares(&self, window: &Window) -> Vec<f32> {
        let last = self.heads.len().saturating_sub(1);
        let wide = |words: &SharedString, size: f32| {
            let run = window.text_style().to_run(words.len());
            let text = window.text_system();
            let line = text.shape_line(words.clone(), px(size), &[run], None);
            f32::from(line.width())
        };
        let columns = self.heads.iter().enumerate().map(|(at, head)| {
            let cells = self.rows.iter().filter_map(|row| row.get(at));
            let widest = cells.map(|words| wide(words, 13.0));
            let widest = widest.fold(wide(head, 12.0), f32::max);
            widest + if at == last { 0.0 } else { BEHIND }
        });
        let columns: Vec<f32> = columns.collect();
        let whole = columns.iter().sum::<f32>().max(1.0);
        columns.into_iter().map(|wide| wide / whole).collect()
    }
}

/// One line of cells, the first at the left of its column and the others at the right.
fn line(cells: Vec<SharedString>, shares: &[f32], height: Pixels) -> Div {
    let last = shares.len().saturating_sub(1);
    let cells = cells.into_iter().zip(shares).enumerate();
    let cells = cells.map(|(at, (words, share))| {
        div()
            .flex_none()
            .w(relative(*share))
            .when(at < last, |cell| cell.pr(px(BEHIND)))
            .when(at > 0, |cell| cell.text_right())
            .truncate()
            .child(words)
    });
    div().flex().items_center().h(height).children(cells)
}

impl RenderOnce for FigureTable {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors;
        let shares = self.shares(window);
        let rows = self.rows.into_iter().map(|cells| {
            let row = line(cells, &shares, px(ROW)).text_body();
            row.border_t_1().border_color(colors.line)
        });
        let rows: Vec<Div> = rows.collect();
        let heads = line(self.heads, &shares, px(HEADS)).text_meta();
        div()
            .w_full()
            .child(heads.text_color(colors.soft))
            .children(rows)
    }
}
