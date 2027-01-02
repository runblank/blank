//! Columns for one number over time.

use std::rc::Rc;

use blank_theme::{ActiveTheme, ThemeColors};
use gpui::{
    App, BorderStyle, Bounds, BoxShadow, Corners, ElementId, FontWeight, Hsla, IntoElement, Pixels,
    Point, RenderOnce, SharedString, TextAlign, Window, canvas, div, fill, outline, point,
    prelude::*, px, size,
};

use crate::{
    charts::{ChartMemory, ChartText, META, shape_line, text_width, track_pointer},
    sizes::CORNER_CONTROL,
};

/// The room over the top line, the width of the figures beside the lines, and the height of the
/// days under them.
const OVER: f32 = 8.0;
const FIGURES: f32 = 46.0;
const DAYS: f32 = 26.0;

/// How far the figures stand from the lines, and the widest column.
const FIGURE_GAP: f32 = 10.0;
const WIDEST: f32 = 18.0;

/// The value of the day under the pointer.
const VALUE: ChartText = ChartText {
    size: 13.0,
    line_height: 17.0,
    weight: FontWeight::SEMIBOLD,
};
const DAY: ChartText = ChartText {
    line_height: 17.0,
    ..META
};

/// Writes a value.
type Write = Rc<dyn Fn(f64) -> String>;

/// One number over time: a column for each day between three lines, all in one color. Under
/// them stand the first, the middle and the last day, and the day under the pointer shows its
/// value.
#[derive(IntoElement)]
pub struct DayChart {
    id: ElementId,
    days: Vec<(SharedString, f64)>,
    write: Write,
    height: f32,
}

impl DayChart {
    /// A chart of these days, each with its name and its value, the oldest first. `write` puts
    /// a value into words.
    pub fn new(
        id: impl Into<ElementId>,
        days: Vec<(SharedString, f64)>,
        write: impl Fn(f64) -> String + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            days,
            write: Rc::new(write),
            height: 138.0,
        }
    }

    /// Makes the columns this high, with the room over them.
    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }
}

impl RenderOnce for DayChart {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors;
        let memory = window.use_keyed_state(self.id, cx, |_, _| ChartMemory::default());
        let (days, write) = (self.days, self.write);
        let chart = canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| {
                let plot = Bounds::from_corners(
                    bounds.origin + point(px(FIGURES), px(OVER)),
                    bounds.bottom_right() - point(px(0.0), px(DAYS)),
                );
                let count = days.len();
                track_pointer(window, &memory, move |at| {
                    let over = plot.contains(&at) && count > 0;
                    let share = (at.x - plot.left()) / plot.size.width;
                    over.then(|| ((share * count as f32) as usize).min(count - 1))
                });
                let over = memory.read(cx).hovered.filter(|over| *over < count);
                draw(plot, &days, &write, over, &colors, window, cx);
            },
        );
        div()
            .w_full()
            .h(px(self.height + DAYS))
            .child(chart.size_full())
    }
}

fn draw(
    plot: Bounds<Pixels>,
    days: &[(SharedString, f64)],
    write: &Write,
    over: Option<usize>,
    colors: &ThemeColors,
    window: &mut Window,
    cx: &mut App,
) {
    let step = step(days.iter().map(|(_, value)| *value));
    for line in [2.0, 1.0, 0.0] {
        let y = plot.bottom() - plot.size.height * (line / 2.0);
        let color = if line == 0.0 {
            colors.edge
        } else {
            colors.line
        };
        let at = Bounds::new(
            point(plot.left(), y - px(1.0)),
            size(plot.size.width, px(1.0)),
        );
        window.paint_quad(fill(at, color));
        let figure = write(step * f64::from(line));
        let wide = text_width(window, &figure, META, colors.soft);
        let at = point(plot.left() - px(FIGURE_GAP) - wide, y - px(8.0));
        write_line(&figure, META, colors.soft, at, window, cx);
    }
    let Some((last, _)) = days.last() else {
        return;
    };
    let room = plot.size.width / days.len() as f32;
    for (at, (_, value)) in days.iter().enumerate() {
        let left = plot.left() + room * at as f32;
        if over == Some(at) {
            let whole = Bounds::new(point(left, plot.top()), size(room, plot.size.height));
            window.paint_quad(fill(whole, colors.hover));
        }
        let high = plot.size.height * (value / (step * 2.0)).clamp(0.0, 1.0) as f32;
        let wide = (room - px(2.0)).min(px(WIDEST)).max(px(1.0));
        let corner = point(left + (room - wide) / 2.0, plot.bottom() - high);
        let round = px(3.0).min(high).min(wide / 2.0);
        let corners = Corners {
            top_left: round,
            top_right: round,
            bottom_right: px(0.0),
            bottom_left: px(0.0),
        };
        let column = Bounds::new(corner, size(wide, high));
        window.paint_quad(fill(column, colors.main).corner_radii(corners));
    }
    let wide = |words: &str, window: &Window| text_width(window, words, META, colors.soft);
    let (first, middle) = (&days[0].0, &days[days.len() / 2].0);
    let [one, two, three] = [first, middle, last].map(|words| wide(words, window));
    let free = (plot.size.width - one - two - three) / 2.0;
    let under = plot.bottom() + px(8.0);
    // In a narrow chart the day in the middle would run into the others.
    let middle = (free >= px(8.0)).then_some((middle, one + free));
    let ends = [(first, px(0.0)), (last, plot.size.width - three)];
    for (words, left) in ends.into_iter().chain(middle) {
        let at = point(plot.left() + left, under);
        write_line(words, META, colors.soft, at, window, cx);
    }
    if let Some((at, (day, value))) = over.and_then(|over| Some((over, days.get(over)?))) {
        let middle = room * (at as f32 + 0.5);
        draw_value(plot, middle, day, &write(*value), colors, window, cx);
    }
}

/// The value of one day over the columns, in the middle of its own as far as there is room.
fn draw_value(
    plot: Bounds<Pixels>,
    middle: Pixels,
    day: &str,
    value: &str,
    colors: &ThemeColors,
    window: &mut Window,
    cx: &mut App,
) {
    let words = [(value, VALUE, colors.ink), (day, DAY, colors.soft)];
    let widths = words.map(|(words, style, color)| text_width(window, words, style, color));
    let whole = size(widths[0].max(widths[1]) + px(20.0), px(46.0));
    let most = (plot.size.width - whole.width).max(px(0.0));
    let left = (middle - whole.width / 2.0).clamp(px(0.0), most);
    let whole = Bounds::new(plot.origin + point(left, px(-4.0)), whole);
    let corner: Corners<Pixels> = px(CORNER_CONTROL).into();
    let shade = BoxShadow::new(px(0.0), px(4.0), colors.shade).blur_radius(px(14.0));
    window.paint_drop_shadows(whole, corner, &[shade]);
    window.paint_quad(fill(whole, colors.raise).corner_radii(corner));
    window.paint_quad(outline(whole, colors.edge, BorderStyle::Solid).corner_radii(corner));
    for (at, (words, style, color)) in words.into_iter().enumerate() {
        let at = whole.origin + point(px(10.0), px(6.0) + px(17.0) * at as f32);
        write_line(words, style, color, at, window, cx);
    }
}

fn write_line(
    words: &str,
    style: ChartText,
    color: Hsla,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let line = shape_line(window, words, style, color);
    let high = px(style.line_height);
    line.paint(at, high, TextAlign::Left, None, window, cx).ok();
}

/// How much lies between two lines: an even number, so that all values fit under the top one.
/// Whole values have whole lines.
fn step(values: impl Iterator<Item = f64> + Clone) -> f64 {
    let most = values.clone().fold(1.0, f64::max);
    let size = 10_f64.powf(most.log10().floor());
    let steps = [1.0, 2.0, 2.5, 5.0, 10.0].map(|step| step * size);
    let step = steps.into_iter().find(|step| step * 2.0 >= most);
    let step = step.unwrap_or(most);
    let whole = values.clone().all(|value| value.fract() == 0.0);
    if whole { step.ceil() } else { step }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_stand_at_even_numbers() {
        let of = |values: &[f64]| step(values.iter().copied());
        assert_eq!(of(&[84.0, 3.0]), 50.0);
        assert_eq!(of(&[0.0]), 1.0);
        assert_eq!(of(&[5.0]), 3.0);
        assert_eq!(of(&[4.5]), 2.5);
        assert_eq!(of(&[41.0]), 25.0);
        assert_eq!(of(&[1000.0]), 1000.0);
    }
}
