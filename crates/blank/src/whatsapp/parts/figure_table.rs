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

/// The widest a single word makes a column. A longer one is broken.
const LONG_WORD: f32 = 160.0;

/// How wide a column is for its longest words on one line, and for its longest single word.
struct Column {
    whole: f32,
    least: f32,
}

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
    /// under every row. Where the words don't fit beside each other they wrap, and the table
    /// gets wider than its place rather than break a word.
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

    /// How wide the columns are.
    fn columns(&self, window: &Window) -> Vec<Column> {
        let last = self.heads.len().saturating_sub(1);
        let wide = |words: &str, size: f32, weight: FontWeight| {
            let mut run = window.text_style().to_run(words.len());
            run.font.weight = weight;
            let text = window.text_system();
            let words = SharedString::from(words.to_string());
            f32::from(text.shape_line(words, px(size), &[run], None).width()).ceil()
        };
        let columns = self.heads.iter().enumerate().map(|(at, head)| {
            let weight = match at {
                0 => self.name_weight(),
                _ => FontWeight::NORMAL,
            };
            let cells = self.rows.iter().filter_map(|row| row.get(at));
            let cells = cells.map(|words| (words, 13.0, weight));
            let cells = cells.chain([(head, 12.0, FontWeight::NORMAL)]);
            let (mut whole, mut word) = (0.0_f32, 0.0_f32);
            for (words, size, weight) in cells {
                whole = whole.max(wide(words, size, weight));
                let words = words.split_whitespace();
                word = words.fold(word, |most, one| most.max(wide(one, size, weight)));
            }
            let behind = if at == last { 0.0 } else { self.behind() };
            Column {
                whole: whole + behind,
                least: word.min(LONG_WORD) + behind,
            }
        });
        columns.collect()
    }

    /// One line of cells, the first at the left of its column and the others at the right.
    /// A cell that isn't there is empty.
    fn line(&self, cells: &[SharedString], columns: &[Column], name: FontWeight) -> Div {
        let last = columns.len().saturating_sub(1);
        let whole: f32 = columns.iter().map(|column| column.whole).sum();
        let cells = columns.iter().enumerate().map(|(at, column)| {
            div()
                .map(|cell| match self.named {
                    true => cell
                        .flex_basis(px(column.whole))
                        .flex_grow(column.whole)
                        .flex_shrink_1()
                        .min_w(px(column.least)),
                    false => cell
                        .flex_none()
                        .w(relative(column.whole / whole.max(1.0)))
                        .truncate(),
                })
                .when(at < last, |cell| cell.pr(px(self.behind())))
                .when(at > 0, |cell| cell.text_right())
                .when(at == 0, |cell| cell.font_weight(name))
                .child(cells.get(at).cloned().unwrap_or_default())
        });
        div().flex().items_center().children(cells)
    }
}

impl RenderOnce for FigureTable {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors;
        let columns = self.columns(window);
        let least: f32 = columns.iter().map(|column| column.least).sum();
        let rows = self.rows.iter().map(|cells| {
            let row = self.line(cells, &columns, self.name_weight());
            let row = row.text_body().border_color(colors.line);
            match self.named {
                true => row.min_h(px(ROW)).py(px(6.0)).border_b_1(),
                false => row.h(px(ROW)).border_t_1(),
            }
        });
        let heads = self.line(&self.heads, &columns, FontWeight::NORMAL);
        let heads = heads.text_meta().text_color(colors.soft);
        let heads = match self.named {
            true => heads.min_h(px(HEADS)).py(px(3.0)).border_b_1(),
            false => heads.h(px(HEADS)),
        };
        div()
            .w_full()
            .when(self.named, |table| table.min_w(px(least)))
            .child(heads.border_color(colors.edge))
            .children(rows.collect::<Vec<_>>())
    }
}
