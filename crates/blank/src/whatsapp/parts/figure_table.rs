//! A small table of figures that is shown whole, such as what each number sent.

use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use gpui::{
    App, Div, FontWeight, IntoElement, RenderOnce, SharedString, Window, div, prelude::*, px,
    relative,
};

/// The height of the line with the names of the columns, and of a row.
const HEADS: f32 = 26.0;
const ROW: f32 = 32.0;

/// A table whose first column says what the figures at the right of it are of. It fills its
/// width, and each column gets as much of it as its longest words need beside the others.
#[derive(IntoElement)]
pub struct FigureTable {
    heads: Vec<SharedString>,
    rows: Vec<Vec<SharedString>>,
    named: bool,
}

impl FigureTable {
    pub fn new<T: Into<SharedString>>(heads: impl IntoIterator<Item = T>) -> Self {
        Self {
            heads: heads.into_iter().map(Into::into).collect(),
            rows: Vec::new(),
            named: false,
        }
    }

    /// Lets the first column stand out as the names of what the rows are about, with a line
    /// under every row.
    pub fn named(mut self) -> Self {
        self.named = true;
        self
    }

    /// The room behind every column but the last.
    fn behind(&self) -> f32 {
        if self.named { 12.0 } else { 10.0 }
    }

    /// How strong the words of the first column are.
    fn name_weight(&self) -> FontWeight {
        match self.named {
            true => FontWeight(550.0),
            false => FontWeight::NORMAL,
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
        let wide = |words: &SharedString, size: f32, weight: FontWeight| {
            let mut run = window.text_style().to_run(words.len());
            run.font.weight = weight;
            let text = window.text_system();
            let line = text.shape_line(words.clone(), px(size), &[run], None);
            f32::from(line.width())
        };
        let columns = self.heads.iter().enumerate().map(|(at, head)| {
            let cells = self.rows.iter().filter_map(|row| row.get(at));
            let weight = match at {
                0 => self.name_weight(),
                _ => FontWeight::NORMAL,
            };
            let widest = cells.map(|words| wide(words, 13.0, weight));
            let widest = widest.fold(wide(head, 12.0, FontWeight::NORMAL), f32::max);
            widest + if at == last { 0.0 } else { self.behind() }
        });
        let columns: Vec<f32> = columns.collect();
        let whole = columns.iter().sum::<f32>().max(1.0);
        columns.into_iter().map(|wide| wide / whole).collect()
    }

    /// One line of cells, the first at the left of its column and the others at the right.
    /// A cell that isn't there is empty.
    fn line(&self, cells: &[SharedString], shares: &[f32], name: FontWeight) -> Div {
        let last = shares.len().saturating_sub(1);
        let cells = shares.iter().enumerate().map(|(at, share)| {
            div()
                .flex_none()
                .w(relative(*share))
                .when(at < last, |cell| cell.pr(px(self.behind())))
                .when(at > 0, |cell| cell.text_right())
                .when(at == 0, |cell| cell.font_weight(name))
                .truncate()
                .child(cells.get(at).cloned().unwrap_or_default())
        });
        div().flex().items_center().children(cells)
    }
}

impl RenderOnce for FigureTable {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors;
        let shares = self.shares(window);
        let rows = self.rows.iter().map(|cells| {
            let row = self.line(cells, &shares, self.name_weight()).h(px(ROW));
            let row = row.text_body().border_color(colors.line);
            if self.named {
                row.border_b_1()
            } else {
                row.border_t_1()
            }
        });
        let heads = self.line(&self.heads, &shares, FontWeight::NORMAL);
        let heads = heads.h(px(HEADS)).text_meta().text_color(colors.soft);
        div()
            .w_full()
            .child(heads.when(self.named, |heads| {
                heads.border_b_1().border_color(colors.edge)
            }))
            .children(rows.collect::<Vec<_>>())
    }
}
