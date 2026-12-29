use std::rc::Rc;
use std::time::Instant;

use blank_theme::ThemeColors;
use gpui::{
    App, BorderStyle, Bounds, BoxShadow, Corners, DispatchPhase, Entity, Font, FontStyle,
    FontWeight, Hsla, LineCap, LineJoin, MouseButton, MouseExitEvent, MouseMoveEvent, MouseUpEvent,
    PathBuilder, PathStyle, Pixels, Point, ShapedLine, SharedString, StrokeOptions, TextAlign,
    TextRun, Window, fill, outline, point, px, size,
};

use crate::motion::ChartSlide;
use crate::{UI_FONT, ui_font_features};

/// What a part remembers between frames: the label under the pointer, where it is,
/// and how its values are moving to new ones.
pub(crate) struct ChartMemory {
    /// The index of the label under the pointer, when there is one.
    pub hovered: Option<usize>,
    /// Where the pointer stands, when it is over a label.
    pub pointer: Option<Point<Pixels>>,
    /// The values being shown, moving to the ones the chart was given.
    slide: ChartSlide,
    /// The values the chart was last given.
    target: Vec<f64>,
    /// Whether the chart has been drawn once already.
    seen: bool,
}

impl Default for ChartMemory {
    fn default() -> Self {
        Self {
            hovered: None,
            pointer: None,
            slide: ChartSlide::new(&[]),
            target: Vec::new(),
            seen: false,
        }
    }
}

impl ChartMemory {
    /// The values shown now and whether they are still moving. The first
    /// drawing stands at `values` at once.
    fn values_at(&mut self, values: &[f64], now: Instant, reduce_motion: bool) -> (Vec<f64>, bool) {
        if !self.seen {
            self.seen = true;
            self.slide = ChartSlide::new(values);
            self.target = values.to_vec();
            return (values.to_vec(), false);
        }
        let changed = self.target.len() != values.len()
            || self
                .target
                .iter()
                .zip(values)
                .any(|(old, new)| old.to_bits() != new.to_bits());
        if changed {
            self.target = values.to_vec();
            self.slide.set(values, now, reduce_motion);
        }
        let moving = self.slide.moving(now);
        (self.slide.values(now), moving)
    }
}

/// The values a chart shows at `now`, moving from the old ones to `values`.
pub(crate) fn slide_values(
    window: &mut Window,
    state: &Entity<ChartMemory>,
    values: &[f64],
    cx: &mut App,
) -> Vec<f64> {
    let now = cx.background_executor().now();
    let reduce = cx.reduce_motion();
    let (shown, moving) = state.update(cx, |memory, _| memory.values_at(values, now, reduce));
    if moving {
        window.request_animation_frame();
    }
    shown
}

/// The series with each value replaced by the one shown now, keeping missing
/// values missing.
pub(crate) fn slide_series(
    window: &mut Window,
    state: &Entity<ChartMemory>,
    series: &[ChartSeries],
    labels: usize,
    cx: &mut App,
) -> Vec<ChartSeries> {
    let mut flat = Vec::with_capacity(series.len() * labels);
    for item in series {
        for index in 0..labels {
            flat.push(
                item.values
                    .get(index)
                    .copied()
                    .filter(|value| value.is_finite())
                    .unwrap_or(0.0),
            );
        }
    }
    let shown = slide_values(window, state, &flat, cx);
    series
        .iter()
        .enumerate()
        .map(|(series_index, item)| {
            let mut copy = item.clone();
            copy.values = (0..labels)
                .map(|index| {
                    let original = item
                        .values
                        .get(index)
                        .copied()
                        .filter(|value| value.is_finite());
                    match original {
                        Some(_) => shown[series_index * labels + index],
                        None => f64::NAN,
                    }
                })
                .collect();
            copy
        })
        .collect()
}

/// What a part calls when one of its labels is clicked.
pub(crate) type ChartTap = Rc<dyn Fn(usize, &mut Window, &mut App) + 'static>;

/// Wraps a label click handler for a part.
pub(crate) fn tap(handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> ChartTap {
    Rc::new(handler)
}

/// Calls `on_click` with a label's index when the left button is released on it.
pub(crate) fn on_label_click(
    window: &mut Window,
    on_click: Option<&ChartTap>,
    locate: impl Fn(Point<Pixels>) -> Option<usize> + 'static,
) {
    let Some(handler) = on_click.cloned() else {
        return;
    };
    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble || event.button != MouseButton::Left {
            return;
        }
        if let Some(index) = locate(event.position) {
            handler(index, window, cx);
            cx.stop_propagation();
        }
    });
}

/// Records the label under the pointer and where it is, redrawing when either changes.
/// `locate` gives the label's index for a pointer, or `None` when it is off the plot.
pub(crate) fn track_pointer(
    window: &mut Window,
    state: &Entity<ChartMemory>,
    locate: impl Fn(Point<Pixels>) -> Option<usize> + 'static,
) {
    let move_state = state.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble {
            return;
        }
        let hovered = locate(event.position);
        let pointer = hovered.map(|_| event.position);
        let (was_hovered, was_pointer) = {
            let memory = move_state.read(cx);
            (memory.hovered, memory.pointer)
        };
        if was_hovered != hovered || was_pointer != pointer {
            move_state.update(cx, |memory, _| {
                memory.hovered = hovered;
                memory.pointer = pointer;
            });
            window.refresh();
        }
    });
    let exit_state = state.clone();
    window.on_mouse_event(move |_: &MouseExitEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble || exit_state.read(cx).hovered.is_none() {
            return;
        }
        exit_state.update(cx, |memory, _| {
            memory.hovered = None;
            memory.pointer = None;
        });
        window.refresh();
    });
}

const BOX_GAP: f32 = 12.0;
const BOX_PAD: f32 = 8.0;
const BOX_CORNER: f32 = 6.0;
const BOX_STROKE: f32 = 12.0;
const BOX_INNER_GAP: f32 = 6.0;
const BOX_COLUMN_GAP: f32 = 12.0;
const BOX_LINE_GAP: f32 = 4.0;
const ZERO: Pixels = px(0.0);

/// One row of the box: its colour stroke, name, figure and optional note.
pub(crate) type ChartBoxRow = (
    Option<Hsla>,
    SharedString,
    SharedString,
    Option<SharedString>,
);

pub(crate) struct ChartBox {
    pub label: Option<SharedString>,
    pub rows: Vec<ChartBoxRow>,
}

/// The figure of a series at `index`: its ready text, or the value written with `format`.
pub(crate) fn figure_text(
    series: &ChartSeries,
    index: usize,
    value: f64,
    format: &FigureFormat,
) -> SharedString {
    let shown = series.shown.as_ref().and_then(|shown| shown.get(index));
    if let Some(text) = shown.and_then(|text| text.as_ref()) {
        text.clone()
    } else {
        format_figure_with(value, format, format.decimal_places()).into()
    }
}

fn box_position(pointer: Pixels, gap: Pixels, length: Pixels, low: Pixels, high: Pixels) -> Pixels {
    let mut start = pointer + gap;
    if start + length > high {
        start = pointer - gap - length;
    }
    start.clamp(low, (high - length).max(low))
}

pub(crate) fn draw_chart_box(
    window: &mut Window,
    cx: &mut App,
    bounds: Bounds<Pixels>,
    pointer: Point<Pixels>,
    content: &ChartBox,
    colors: &ThemeColors,
) {
    let pad = px(BOX_PAD);
    let gap = px(BOX_GAP);
    let soft = colors.soft;
    let ink = colors.ink;
    let on = |yes: bool| if yes { 1.0_f32 } else { 0.0_f32 };
    let max = (bounds.size.width - pad * 2.0).max(ZERO);
    let lbl = content
        .label
        .as_ref()
        .map(|t| ellipsize(window, t, max, META, soft));
    let lbl_w = lbl
        .as_ref()
        .map_or(ZERO, |t| text_width(window, t, META, soft));
    let fig_w = content
        .rows
        .iter()
        .map(|r| text_width(window, &r.2, STRONG, ink))
        .fold(ZERO, Pixels::max);
    let note_w = content
        .rows
        .iter()
        .filter_map(|r| r.3.as_ref())
        .map(|n| text_width(window, n, BODY, soft))
        .fold(ZERO, Pixels::max);
    let note_w = note_w + px(BOX_INNER_GAP) * on(note_w > ZERO);
    let (stroke, gap_in) = (px(BOX_STROKE), px(BOX_INNER_GAP));
    let fig_part = fig_w + px(BOX_COLUMN_GAP) * on(fig_w > ZERO);
    let fixed = stroke + gap_in + fig_part + note_w;
    let name_max = (max - fixed).max(ZERO);
    let mut names = Vec::with_capacity(content.rows.len());
    let mut names_w = ZERO;
    for row in &content.rows {
        let name = ellipsize(window, &row.1, name_max, BODY, soft);
        names_w = names_w.max(text_width(window, &name, BODY, soft));
        names.push(name);
    }
    let inner_w = lbl_w.max(fixed + names_w).min(max);
    let box_w = inner_w + pad * 2.0;
    let lbl_h = px(META.line_height) * on(lbl.is_some());
    let gap_h = px(BOX_LINE_GAP) * on(lbl.is_some() && !content.rows.is_empty());
    let box_h = pad * 2.0 + lbl_h + gap_h + px(BODY.line_height * content.rows.len() as f32);
    let left = box_position(pointer.x, gap, box_w, bounds.left(), bounds.right());
    let top = box_position(pointer.y, gap, box_h, bounds.top(), bounds.bottom());
    let corner: Corners<Pixels> = px(BOX_CORNER).into();
    let box_bounds = Bounds::new(point(left, top), size(box_w, box_h));
    let shadow = [BoxShadow::new(px(0.0), px(7.0), colors.shade).blur_radius(px(20.0))];
    window.paint_drop_shadows(box_bounds, corner, &shadow);
    window.paint_quad(fill(box_bounds, colors.raise).corner_radii(corner));
    let border = outline(box_bounds, colors.edge, BorderStyle::Solid).corner_radii(corner);
    window.paint_quad(border);
    macro_rules! box_text {
        ($text:expr, $style:expr, $color:expr, $at:expr) => {{
            let line = shape_line(window, $text, $style, $color);
            let _ = line.paint(
                $at,
                px($style.line_height),
                TextAlign::Left,
                None,
                window,
                cx,
            );
        }};
    }
    let mut y = top + pad;
    if let Some(label) = &lbl {
        box_text!(label, META, soft, point(left + pad, y));
        y += lbl_h + gap_h;
    }
    let figure_x = left + pad + inner_w - note_w - fig_w;
    for (index, (color, _, figure, note)) in content.rows.iter().enumerate() {
        if let Some(color) = color {
            let stroke_y = y + px((BODY.line_height - 2.0) * 0.5);
            let mark = Bounds::new(point(left + pad, stroke_y), size(stroke, px(2.0)));
            window.paint_quad(fill(mark, *color).corner_radii(px(1.0)));
        }
        let name_x = left + pad + stroke + gap_in;
        box_text!(&names[index], BODY, soft, point(name_x, y));
        box_text!(figure, STRONG, ink, point(figure_x, y));
        if let Some(note) = note {
            box_text!(note, BODY, soft, point(figure_x + fig_w + gap_in, y));
        }
        y += px(BODY.line_height);
    }
}

/// The painted text styles shared by the charts.
#[derive(Clone, Copy)]
pub(crate) struct ChartText {
    /// The font size in pixels.
    pub size: f32,
    /// The line height in pixels.
    pub line_height: f32,
    /// The font weight.
    pub weight: FontWeight,
}

/// The side of a legend square.
const LEGEND_SQUARE: f32 = 8.0;
/// The gap between a legend square and its words.
const LEGEND_TEXT_GAP: f32 = 6.0;
/// The gap between two legend entries.
const LEGEND_ENTRY_GAP: f32 = 14.0;

/// Meta text: 12/16 regular.
pub(crate) const META: ChartText = ChartText {
    size: 12.0,
    line_height: 16.0,
    weight: FontWeight::NORMAL,
};

/// Body text: 13/18 regular.
pub(crate) const BODY: ChartText = ChartText {
    size: 13.0,
    line_height: 18.0,
    weight: FontWeight::NORMAL,
};

/// Strong text: 13/18 medium.
pub(crate) const STRONG: ChartText = ChartText {
    size: 13.0,
    line_height: 18.0,
    weight: FontWeight::MEDIUM,
};

/// The bounds, colours and format shared while drawing one chart.
pub(crate) struct DrawContext<'a> {
    /// The room the whole chart is given.
    pub bounds: Bounds<Pixels>,
    /// The active theme's colours.
    pub colors: &'a ThemeColors,
    /// How the caller wants figures written.
    pub format: &'a FigureFormat,
}

/// The area a chart draws its plot in.
#[derive(Clone, Copy)]
pub(crate) struct PlotArea {
    /// The left edge of the grid lines, after the axis.
    pub left: Pixels,
    /// The right edge of the grid lines.
    pub right: Pixels,
    /// The top grid line.
    pub top: Pixels,
    /// The bottom grid line.
    pub bottom: Pixels,
}

impl PlotArea {
    /// The y position of `value` within the plot area.
    pub(crate) fn y_for(&self, value: f64, scale: &Scale) -> Pixels {
        let span = (scale.max - scale.min).max(f64::EPSILON);
        let fraction = ((value - scale.min) / span).clamp(0.0, 1.0) as f32;
        self.bottom - (self.bottom - self.top) * fraction
    }
}

/// The left axis of a chart: its width and the figure of each grid line.
pub(crate) struct Axis {
    /// The width of the axis, the widest figure plus 8.
    pub width: Pixels,
    /// The figure of each grid line, in order.
    pub labels: Vec<String>,
}

/// How the caller wants figures written: words before and after, and decimal places.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FigureFormat {
    prefix: Option<SharedString>,
    suffix: Option<SharedString>,
    decimals: u8,
}

impl FigureFormat {
    /// Creates a format for whole numbers with no words before or after.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the words placed before each figure.
    pub fn prefix(mut self, prefix: impl Into<SharedString>) -> Self {
        self.prefix = Some(prefix.into());
        self
    }

    /// Sets the words placed after each figure.
    pub fn suffix(mut self, suffix: impl Into<SharedString>) -> Self {
        self.suffix = Some(suffix.into());
        self
    }

    /// Sets how many decimal places to show, from 0 to 2.
    pub fn decimals(mut self, decimals: u8) -> Self {
        self.decimals = decimals;
        self
    }

    /// Reads a `to_char` pattern such as `FM$999,990.00` as the words before and after a
    /// figure and its number of decimals. A pattern with no digit says nothing.
    pub fn from_pattern(pattern: &str) -> Self {
        let cleaned = pattern.replace("FM", "");
        let chars: Vec<char> = cleaned.chars().collect();
        let Some(first) = chars.iter().position(|c| *c == '9' || *c == '0') else {
            return Self::default();
        };
        let Some(last) = chars.iter().rposition(|c| *c == '9' || *c == '0') else {
            return Self::default();
        };
        let prefix: String = chars[..first].iter().collect();
        let suffix: String = chars[last + 1..].iter().collect();
        let middle: String = chars[first..=last].iter().collect();
        let decimals = middle
            .split_once(['.', 'D'])
            .map(|(_, fraction)| {
                fraction
                    .chars()
                    .filter(|c| *c == '9' || *c == '0')
                    .count()
                    .min(2) as u8
            })
            .unwrap_or(0);
        let mut format = Self::new();
        if !prefix.is_empty() {
            format = format.prefix(prefix);
        }
        if !suffix.is_empty() {
            format = format.suffix(suffix);
        }
        if decimals > 0 {
            format = format.decimals(decimals);
        }
        format
    }

    /// The number of decimal places to show, kept between 0 and 2.
    pub(crate) fn decimal_places(&self) -> u8 {
        self.decimals.min(2)
    }
}

/// One of the colours a chart may draw a series or a part in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChartColor {
    /// Blue.
    Blue,
    /// Amber.
    Amber,
    /// Teal.
    Teal,
    /// Red.
    Red,
    /// Violet.
    Violet,
    /// Green.
    Green,
    /// Grey.
    Grey,
}

impl ChartColor {
    /// The theme colour for this chart colour.
    pub(crate) fn hsla(self, colors: &ThemeColors) -> Hsla {
        match self {
            ChartColor::Blue => colors.chart[0],
            ChartColor::Amber => colors.chart[1],
            ChartColor::Teal => colors.chart[2],
            ChartColor::Red => colors.chart[3],
            ChartColor::Violet => colors.chart[4],
            ChartColor::Green => colors.chart[5],
            ChartColor::Grey => colors.mid,
        }
    }
}

/// One series of a chart: its name, its values and optional ready-made figure texts.
#[derive(Clone, Default)]
pub struct ChartSeries {
    pub(crate) name: SharedString,
    pub(crate) values: Vec<f64>,
    pub(crate) shown: Option<Vec<Option<SharedString>>>,
    pub(crate) color: Option<ChartColor>,
}

impl ChartSeries {
    /// Creates a series with a name and its values. Non-finite values count as missing.
    pub fn new(name: impl Into<SharedString>, values: Vec<f64>) -> Self {
        Self {
            name: name.into(),
            values,
            shown: None,
            color: None,
        }
    }

    /// Draws the series in the named chart colour.
    pub fn color(mut self, color: ChartColor) -> Self {
        self.color = Some(color);
        self
    }

    /// Gives a ready-to-read text for each value, lined up with the values.
    pub fn shown(mut self, shown: Vec<Option<SharedString>>) -> Self {
        self.shown = Some(shown);
        self
    }

    /// Gives a ready-to-read text for every value, lined up with the values.
    pub fn shown_texts(mut self, shown: Vec<impl Into<SharedString>>) -> Self {
        self.shown = Some(shown.into_iter().map(|text| Some(text.into())).collect());
        self
    }
}

/// Writes a figure with digit grouping, words before and after, and up to four `decimals`.
pub(crate) fn format_figure_with(value: f64, format: &FigureFormat, decimals: u8) -> String {
    if !value.is_finite() {
        return String::new();
    }
    let decimals = decimals.min(4) as usize;
    let abs_text = format!("{:.*}", decimals, value.abs());
    let nonzero = abs_text.chars().any(|ch| ch.is_ascii_digit() && ch != '0');
    let mut out = String::new();
    if value < 0.0 && nonzero {
        out.push('-');
    }
    if let Some(prefix) = &format.prefix {
        out.push_str(prefix);
    }
    out.push_str(&group_digits(&abs_text));
    if let Some(suffix) = &format.suffix {
        out.push_str(suffix);
    }
    out
}

/// Adds a comma between each group of three digits in the whole part of a number.
fn group_digits(text: &str) -> String {
    let (whole, fraction) = match text.find('.') {
        Some(index) => (&text[..index], &text[index..]),
        None => (text, ""),
    };
    let mut out = String::with_capacity(text.len() + whole.len() / 3);
    for (index, ch) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.push_str(fraction);
    out
}

/// The round scale lines a chart draws, at most five.
#[derive(Clone, Debug)]
pub(crate) struct Scale {
    /// The lowest line.
    pub min: f64,
    /// The highest line.
    pub max: f64,
    /// The round values of the lines in order.
    pub lines: Vec<f64>,
    /// The decimal places needed to tell the lines apart, up to four.
    pub step_decimals: u8,
}

/// Snaps an index near a whole number down to that whole number.
fn snap_floor(x: f64) -> Option<i64> {
    if !x.is_finite() || x.abs() > 1e12 {
        return None;
    }
    let rounded = x.round();
    let value = if (x - rounded).abs() <= 1e-9 * x.abs().max(1.0) {
        rounded
    } else {
        x.floor()
    };
    Some(value as i64)
}

/// Snaps an index near a whole number up to that whole number.
fn snap_ceil(x: f64) -> Option<i64> {
    if !x.is_finite() || x.abs() > 1e12 {
        return None;
    }
    let rounded = x.round();
    let value = if (x - rounded).abs() <= 1e-9 * x.abs().max(1.0) {
        rounded
    } else {
        x.ceil()
    };
    Some(value as i64)
}

/// How many decimal places a round step needs, between 0 and 4.
fn decimals_for_step(step: f64) -> u8 {
    if !step.is_finite() || step <= 0.0 {
        return 0;
    }
    for decimals in 0..=4u8 {
        let scaled = step * 10f64.powi(i32::from(decimals));
        if (scaled - scaled.round()).abs() < 1e-6 {
            return decimals;
        }
    }
    4
}

/// Chooses at most five round scale lines, of 1, 2 or 5 times a power of ten, that cover
/// the values between `min_value` and `max_value`.
pub(crate) fn build_scale(min_value: f64, max_value: f64, include_zero: bool) -> Scale {
    let mut lo = if include_zero {
        min_value.min(0.0)
    } else {
        min_value
    };
    let mut hi = if include_zero {
        max_value.max(0.0)
    } else {
        max_value
    };
    if !lo.is_finite() || !hi.is_finite() {
        lo = 0.0;
        hi = 0.0;
    }
    if !include_zero && lo == hi {
        lo = lo.min(0.0);
        hi = hi.max(0.0);
    }
    if lo == hi {
        return Scale {
            min: 0.0,
            max: 1.0,
            lines: vec![0.0, 1.0],
            step_decimals: 0,
        };
    }
    if lo > hi {
        std::mem::swap(&mut lo, &mut hi);
    }
    let span = hi - lo;
    let exponent = span.log10().floor() as i32;
    let mut chosen: Option<(f64, i64, i64)> = None;
    'steps: for power in (exponent - 2)..=(exponent + 6) {
        for mantissa in [1.0, 2.0, 5.0] {
            let step = mantissa * 10f64.powi(power);
            if !step.is_finite() || step <= 0.0 {
                continue;
            }
            let Some(low_index) = snap_floor(lo / step) else {
                continue;
            };
            let Some(high_index) = snap_ceil(hi / step) else {
                continue;
            };
            if high_index >= low_index && high_index - low_index <= 4 {
                chosen = Some((step, low_index, high_index));
                break 'steps;
            }
        }
    }
    let (step, low_index, high_index) = chosen.unwrap_or_else(|| (span / 4.0, 0, 4));
    let lines: Vec<f64> = (low_index..=high_index)
        .map(|index| {
            let value = index as f64 * step;
            if value == 0.0 { 0.0 } else { value }
        })
        .collect();
    let min = lines.first().copied().unwrap_or(0.0);
    let max = lines.last().copied().unwrap_or(1.0);
    Scale {
        min,
        max,
        lines,
        step_decimals: decimals_for_step(step),
    }
}

/// Text on a chart mark of `color`: white or dark ink, whichever reads better on it,
/// in light and dark alike.
pub(crate) fn text_on(color: Hsla) -> Hsla {
    fn channel(value: f32) -> f32 {
        if value <= 0.03928 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    }
    fn luminance(color: Hsla) -> f32 {
        let rgb = color.to_rgb();
        0.2126 * channel(rgb.r) + 0.7152 * channel(rgb.g) + 0.0722 * channel(rgb.b)
    }
    let dark: Hsla = gpui::rgb(0x222a34).into();
    let lightness = luminance(color);
    let dark_lightness = luminance(dark);
    let white_contrast = 1.05 / (lightness + 0.05);
    let dark_contrast = (lightness + 0.05) / (dark_lightness + 0.05);
    if white_contrast >= dark_contrast {
        gpui::white()
    } else {
        dark
    }
}

/// The colour of a series: the one it names, or the next of the six chart colours.
pub(crate) fn series_color(colors: &ThemeColors, series: &ChartSeries, index: usize) -> Hsla {
    match series.color {
        Some(color) => color.hsla(colors),
        None => colors.chart.get(index).copied().unwrap_or(colors.mid),
    }
}

/// Shapes one line of chart text with equal-width figures.
pub(crate) fn shape_line(window: &Window, text: &str, style: ChartText, color: Hsla) -> ShapedLine {
    let clean: SharedString = if text.contains(['\n', '\r']) {
        text.replace(['\r', '\n'], " ").into()
    } else {
        text.to_owned().into()
    };
    let runs = [TextRun {
        len: clean.len(),
        font: Font {
            family: UI_FONT.into(),
            features: ui_font_features(),
            fallbacks: None,
            weight: style.weight,
            style: FontStyle::Normal,
        },
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    }];
    window
        .text_system()
        .shape_line(clean, px(style.size), &runs, None)
}

/// The width of one line of chart text.
pub(crate) fn text_width(window: &Window, text: &str, style: ChartText, color: Hsla) -> Pixels {
    shape_line(window, text, style, color).width()
}

/// Cuts a line of text with an ellipsis when it is wider than `max_width`.
pub(crate) fn ellipsize(
    window: &Window,
    text: &str,
    max_width: Pixels,
    style: ChartText,
    color: Hsla,
) -> SharedString {
    if text.is_empty() || text_width(window, text, style, color) <= max_width {
        return text.to_owned().into();
    }
    if max_width <= px(0.0) {
        return "".into();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut low = 0usize;
    let mut high = chars.len();
    while low < high {
        let mid = (low + high).div_ceil(2);
        let mut candidate: String = chars[..mid].iter().collect();
        candidate.push('…');
        if text_width(window, &candidate, style, color) <= max_width {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    if low == 0 {
        if text_width(window, "…", style, color) <= max_width {
            return "…".into();
        }
        return "".into();
    }
    let mut out: String = chars[..low].iter().collect();
    out.push('…');
    out.into()
}

/// Draws the title at the top of a chart in `max_width` and returns its bottom edge.
pub(crate) fn draw_title(
    window: &mut Window,
    cx: &mut App,
    bounds: Bounds<Pixels>,
    title: &str,
    colors: &ThemeColors,
) -> Pixels {
    if title.is_empty() {
        return bounds.top();
    }
    paint_title(window, cx, bounds, title, bounds.size.width, colors);
    bounds.top() + px(STRONG.line_height)
}

/// Paints the title at `bounds.origin`, cut to `max_width`.
fn paint_title(
    window: &mut Window,
    cx: &mut App,
    bounds: Bounds<Pixels>,
    title: &str,
    max_width: Pixels,
    colors: &ThemeColors,
) {
    let text = ellipsize(window, title, max_width.max(px(0.0)), STRONG, colors.ink);
    let line = shape_line(window, &text, STRONG, colors.ink);
    let _ = line.paint(
        bounds.origin,
        px(STRONG.line_height),
        TextAlign::Left,
        None,
        window,
        cx,
    );
}

/// Where the next legend entry stands after the ones before it.
#[derive(Clone, Copy)]
struct LegendCursor {
    /// The next left edge to use.
    x: Pixels,
    /// The line the next entry will stand on, from zero.
    line: usize,
    /// Whether the line already holds an entry.
    row_has_entry: bool,
}

impl LegendCursor {
    /// Places one entry of `width`, wrapping to the next line when it does not fit.
    /// Returns the left edge, the line and the cursor after it, or `None` when a third
    /// line would be needed.
    fn place(self, bounds: Bounds<Pixels>, width: Pixels) -> Option<(Pixels, usize, Self)> {
        let wraps = self.row_has_entry && self.x + width > bounds.right() + px(0.5);
        let line = if wraps { self.line + 1 } else { self.line };
        if line >= 2 {
            return None;
        }
        let left = if wraps { bounds.left() } else { self.x };
        let next = Self {
            x: left + width + px(LEGEND_ENTRY_GAP),
            line,
            row_has_entry: true,
        };
        Some((left, line, next))
    }
}

/// The width of one legend entry: its 8 px square, the 6 px gap and its words.
fn legend_entry_width(window: &Window, name: &str, colors: &ThemeColors) -> Pixels {
    px(LEGEND_SQUARE + LEGEND_TEXT_GAP) + text_width(window, name, META, colors.soft)
}

/// Paints one legend entry with its square at `left` and its words beside it.
fn paint_legend_entry(
    window: &mut Window,
    cx: &mut App,
    left: Pixels,
    y: Pixels,
    color: Hsla,
    name: &str,
    colors: &ThemeColors,
) {
    let square_top = y + px(((META.line_height - LEGEND_SQUARE) * 0.5).max(0.0));
    window.paint_quad(
        fill(
            Bounds::new(
                point(left, square_top),
                size(px(LEGEND_SQUARE), px(LEGEND_SQUARE)),
            ),
            color,
        )
        .corner_radii(px(2.0)),
    );
    let line = shape_line(window, name, META, colors.soft);
    let _ = line.paint(
        point(left + px(LEGEND_SQUARE + LEGEND_TEXT_GAP), y),
        px(META.line_height),
        TextAlign::Left,
        None,
        window,
        cx,
    );
}

/// Draws the chart title and, when there are several series, their key at the right of
/// the title line or under it when they do not fit. Returns the bottom edge of the header.
pub(crate) fn draw_header(
    window: &mut Window,
    cx: &mut App,
    bounds: Bounds<Pixels>,
    title: &str,
    series: &[ChartSeries],
    colors: &ThemeColors,
) -> Pixels {
    let title_top = bounds.top();
    let has_title = !title.is_empty();
    let title_bottom = title_top + px(STRONG.line_height);
    if series.len() <= 1 {
        if has_title {
            paint_title(window, cx, bounds, title, bounds.size.width, colors);
            return title_bottom;
        }
        return title_top;
    }
    let max_name_width = (bounds.size.width - px(LEGEND_SQUARE + LEGEND_TEXT_GAP)).max(px(0.0));
    let names: Vec<SharedString> = series
        .iter()
        .map(|item| ellipsize(window, &item.name, max_name_width, META, colors.soft))
        .collect();
    let widths: Vec<Pixels> = names
        .iter()
        .map(|name| legend_entry_width(window, name, colors))
        .collect();
    let entries_width = widths.iter().copied().sum::<Pixels>()
        + px(LEGEND_ENTRY_GAP) * (widths.len().saturating_sub(1) as f32);
    let title_width = bounds.size.width - entries_width - px(16.0);
    let fits_on_title = has_title && entries_width <= bounds.size.width && title_width >= px(80.0);
    if fits_on_title {
        paint_title(window, cx, bounds, title, title_width, colors);
        let mut left = bounds.right() - entries_width;
        let y = title_top + px(((STRONG.line_height - META.line_height) * 0.5).max(0.0));
        for (index, (name, width)) in names.iter().zip(widths.iter()).enumerate() {
            let color = series_color(colors, &series[index], index);
            paint_legend_entry(window, cx, left, y, color, name, colors);
            left = left + *width + px(LEGEND_ENTRY_GAP);
        }
        return title_bottom;
    }
    if has_title {
        paint_title(window, cx, bounds, title, bounds.size.width, colors);
    }
    let legend_top = if has_title {
        title_bottom + px(6.0)
    } else {
        title_top
    };
    let mut cursor = LegendCursor {
        x: bounds.left(),
        line: 0,
        row_has_entry: false,
    };
    let mut cursors = vec![cursor];
    let mut placed: Vec<(usize, SharedString, Pixels, usize)> = Vec::new();
    for (index, (name, width)) in names.iter().zip(widths.iter()).enumerate() {
        let Some((left, line, next)) = cursor.place(bounds, *width) else {
            break;
        };
        placed.push((index, name.clone(), left, line));
        cursor = next;
        cursors.push(cursor);
    }
    let mut overflow: Option<(SharedString, Pixels, usize)> = None;
    if placed.len() < series.len() {
        for shown in (0..=placed.len()).rev() {
            let remaining = series.len() - shown;
            let raw = format!("and {remaining} more");
            let text = ellipsize(
                window,
                &raw,
                bounds.size.width.max(px(0.0)),
                META,
                colors.soft,
            );
            let width = text_width(window, &text, META, colors.soft);
            if let Some((left, line, _next)) = cursors[shown].place(bounds, width) {
                overflow = Some((text, left, line));
                placed.truncate(shown);
                break;
            }
        }
    }
    let mut last_line = 0usize;
    for (index, name, left, line) in &placed {
        let y = legend_top + px(*line as f32 * META.line_height);
        let color = series_color(colors, &series[*index], *index);
        paint_legend_entry(window, cx, *left, y, color, name, colors);
        last_line = last_line.max(*line);
    }
    if let Some((text, left, line)) = &overflow {
        let y = legend_top + px(*line as f32 * META.line_height);
        let line_text = shape_line(window, text, META, colors.soft);
        let _ = line_text.paint(
            point(*left, y),
            px(META.line_height),
            TextAlign::Left,
            None,
            window,
            cx,
        );
        last_line = last_line.max(*line);
    }
    legend_top + px((last_line + 1) as f32 * META.line_height)
}

/// Draws the no-data title and centred message.
pub(crate) fn draw_no_data(
    window: &mut Window,
    cx: &mut App,
    bounds: Bounds<Pixels>,
    title: &str,
    colors: &ThemeColors,
) {
    let title_bottom = draw_title(window, cx, bounds, title, colors);
    let room_top = title_bottom + px(12.0);
    let room_height = (bounds.bottom() - room_top).max(px(0.0));
    let line = shape_line(window, "No data yet.", BODY, colors.soft);
    let x = bounds.left() + ((bounds.size.width - line.width()).max(px(0.0))) * 0.5;
    let y = (room_top + (room_height - px(BODY.line_height)) * 0.5).max(bounds.top());
    let _ = line.paint(
        point(x, y),
        px(BODY.line_height),
        TextAlign::Left,
        None,
        window,
        cx,
    );
}

/// The left axis width and the figure of each grid line.
pub(crate) fn axis_labels(
    scale: &Scale,
    format: &FigureFormat,
    window: &Window,
    colors: &ThemeColors,
) -> Axis {
    let decimals = format.decimal_places().max(scale.step_decimals);
    let labels: Vec<String> = scale
        .lines
        .iter()
        .map(|value| format_figure_with(*value, format, decimals))
        .collect();
    let widest = labels
        .iter()
        .map(|label| text_width(window, label, META, colors.soft))
        .fold(px(0.0), |widest, width| widest.max(width));
    Axis {
        width: widest + px(8.0),
        labels,
    }
}

/// Draws the grid lines and the scale figures at the left axis.
pub(crate) fn draw_grid(
    window: &mut Window,
    cx: &mut App,
    ctx: &DrawContext<'_>,
    plot: PlotArea,
    axis: &Axis,
    scale: &Scale,
) {
    for (value, label) in scale.lines.iter().zip(axis.labels.iter()) {
        let y = plot.y_for(*value, scale);
        let color = if *value == 0.0 {
            ctx.colors.edge
        } else {
            ctx.colors.line
        };
        window.paint_quad(fill(
            Bounds::new(
                point(plot.left, y),
                size((plot.right - plot.left).max(px(0.0)), px(1.0)),
            ),
            color,
        ));
        let line = shape_line(window, label, META, ctx.colors.soft);
        let _ = line.paint(
            point(ctx.bounds.left(), y - px(8.0)),
            px(META.line_height),
            TextAlign::Right,
            Some((axis.width - px(8.0)).max(px(0.0))),
            window,
            cx,
        );
    }
}

/// The range of the last labels that fit in `available_width`, each needing `slot_width`.
/// The newest labels stand at the end, so the earliest ones are left out.
pub(crate) fn fitting_labels(
    count: usize,
    available_width: f32,
    slot_width: f32,
) -> std::ops::Range<usize> {
    if count == 0 {
        return 0..0;
    }
    if !available_width.is_finite()
        || !slot_width.is_finite()
        || available_width <= 0.0
        || slot_width <= 0.0
    {
        return count..count;
    }
    let slots = (available_width / slot_width).floor();
    let keep = if slots >= count as f32 {
        count
    } else if slots <= 0.0 {
        0
    } else {
        slots as usize
    };
    count - keep..count
}

/// Draws the labels under the drawing, thinning them evenly so none overlap.
pub(crate) fn draw_x_labels(
    window: &mut Window,
    cx: &mut App,
    labels: &[SharedString],
    centers: &[Pixels],
    plot: PlotArea,
    y: Pixels,
    colors: &ThemeColors,
) {
    let count = labels.len().min(centers.len());
    if count == 0 {
        return;
    }
    let plot_width = (plot.right - plot.left).max(px(0.0));
    let max_label = px(96.0).min(plot_width);
    if max_label <= px(0.0) {
        return;
    }
    let texts: Vec<SharedString> = labels[..count]
        .iter()
        .map(|label| ellipsize(window, label, max_label, META, colors.soft))
        .collect();
    let widths: Vec<Pixels> = texts
        .iter()
        .map(|text| text_width(window, text, META, colors.soft))
        .collect();
    let drawn_centers: Vec<Pixels> = (0..count)
        .map(|index| {
            let width = widths[index];
            let min_center = plot.left + width * 0.5;
            let max_center = (plot.right - width * 0.5).max(min_center);
            centers[index].max(min_center).min(max_center)
        })
        .collect();
    for index in spread_label_indices(count, &drawn_centers, &widths, px(8.0)) {
        let width = widths[index];
        let left = drawn_centers[index] - width * 0.5;
        let line = shape_line(window, &texts[index], META, colors.soft);
        let _ = line.paint(
            point(left, y),
            px(META.line_height),
            TextAlign::Left,
            None,
            window,
            cx,
        );
    }
}

/// The indices of labels left out evenly so neighbours stand at least `gap` apart,
/// always keeping the first and the last.
fn spread_label_indices(
    count: usize,
    centers: &[Pixels],
    widths: &[Pixels],
    gap: Pixels,
) -> Vec<usize> {
    if count <= 1 {
        return (0..count).collect();
    }
    let chosen = |total: usize| -> Vec<usize> {
        (0..total)
            .map(|step| ((step as f64 * (count - 1) as f64) / (total - 1) as f64).round() as usize)
            .collect()
    };
    let fits = |total: usize| -> bool {
        let indices = chosen(total);
        indices.windows(2).all(|pair| {
            let (left, right) = (pair[0], pair[1]);
            let distance = (centers[right] - centers[left]).abs();
            distance >= (widths[left] + widths[right]) * 0.5 + gap
        })
    };
    if fits(count) {
        return (0..count).collect();
    }
    for total in (2..count).rev() {
        if fits(total) {
            return chosen(total);
        }
    }
    vec![0, count - 1]
}

/* cb additions: stacked, sideways, targets and many points */

/// A line across a bar or line chart at one value.
#[derive(Clone, Debug)]
pub struct ChartTarget {
    pub(crate) value: f64,
    pub(crate) label: Option<SharedString>,
    pub(crate) shown: Option<SharedString>,
}

impl ChartTarget {
    /// Creates a target line at `value`.
    pub fn new(value: f64) -> Self {
        Self {
            value,
            label: None,
            shown: None,
        }
    }

    /// Sets the words that name the target.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Sets the figure written ready to read.
    pub fn shown(mut self, shown: impl Into<SharedString>) -> Self {
        self.shown = Some(shown.into());
        self
    }
}

/// The words that name a target: its own label, or `Target` without one.
pub(crate) fn target_label(target: &ChartTarget) -> SharedString {
    match &target.label {
        Some(label) if !label.is_empty() => label.clone(),
        _ => "Target".into(),
    }
}

/// The figure of a target ready to read, written like the scale's figures without one.
pub(crate) fn target_figure(
    target: &ChartTarget,
    format: &FigureFormat,
    scale: &Scale,
) -> SharedString {
    if let Some(shown) = &target.shown
        && !shown.is_empty()
    {
        return shown.clone();
    }
    let decimals = format.decimal_places().max(scale.step_decimals);
    format_figure_with(target.value, format, decimals).into()
}

/// The box row that names a target and its figure.
pub(crate) fn target_row(
    target: &ChartTarget,
    format: &FigureFormat,
    scale: &Scale,
) -> ChartBoxRow {
    (
        None,
        target_label(target),
        target_figure(target, format, scale),
        None,
    )
}

/// Draws a target's dashed line across the whole plot.
pub(crate) fn draw_target_line(
    window: &mut Window,
    plot: PlotArea,
    scale: &Scale,
    target: &ChartTarget,
    colors: &ThemeColors,
    sideways: bool,
) {
    let mut builder = PathBuilder::stroke(px(1.5))
        .with_style(PathStyle::Stroke(StrokeOptions {
            line_width: 1.5,
            line_cap: LineCap::Butt,
            line_join: LineJoin::Miter,
            ..Default::default()
        }))
        .dash_array(&[px(6.0), px(4.0)]);
    if sideways {
        let x = plot.x_for(target.value, scale);
        builder.move_to(point(x, plot.top));
        builder.line_to(point(x, plot.bottom));
    } else {
        let y = plot.y_for(target.value, scale);
        builder.move_to(point(plot.left, y));
        builder.line_to(point(plot.right, y));
    }
    if let Ok(path) = builder.build() {
        window.paint_path(path, colors.soft);
    }
}

/// Draws a target's name and figure at its line's right end, or right of its top.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_target_label(
    window: &mut Window,
    cx: &mut App,
    plot: PlotArea,
    scale: &Scale,
    target: &ChartTarget,
    format: &FigureFormat,
    colors: &ThemeColors,
    sideways: bool,
) {
    let text = format!(
        "{} {}",
        target_label(target),
        target_figure(target, format, scale)
    );
    let width = text_width(window, &text, META, colors.soft);
    let (left, top) = if sideways {
        let x = plot.x_for(target.value, scale);
        (
            (x + px(4.0)).min(plot.right - width).max(plot.left),
            plot.top,
        )
    } else {
        let y = plot.y_for(target.value, scale);
        (
            (plot.right - width).max(plot.left),
            (y - px(2.0) - px(META.line_height)).max(plot.top),
        )
    };
    let line = shape_line(window, &text, META, colors.soft);
    let _ = line.paint(
        point(left, top),
        px(META.line_height),
        TextAlign::Left,
        None,
        window,
        cx,
    );
}

impl PlotArea {
    /// The x position of `value` along a sideways chart's horizontal scale.
    pub(crate) fn x_for(&self, value: f64, scale: &Scale) -> Pixels {
        let span = (scale.max - scale.min).max(f64::EPSILON);
        let fraction = ((value - scale.min) / span).clamp(0.0, 1.0) as f32;
        self.left + (self.right - self.left) * fraction
    }
}

/// Draws a sideways chart's upright grid lines with the scale figures along the bottom.
pub(crate) fn draw_side_grid(
    window: &mut Window,
    cx: &mut App,
    ctx: &DrawContext<'_>,
    plot: PlotArea,
    scale: &Scale,
) {
    let decimals = ctx.format.decimal_places().max(scale.step_decimals);
    let height = (plot.bottom - plot.top).max(px(0.0));
    for value in &scale.lines {
        let x = plot.x_for(*value, scale);
        let color = if *value == 0.0 {
            ctx.colors.edge
        } else {
            ctx.colors.line
        };
        window.paint_quad(fill(
            Bounds::new(point(x, plot.top), size(px(1.0), height)),
            color,
        ));
        let label = format_figure_with(*value, ctx.format, decimals);
        let width = text_width(window, &label, META, ctx.colors.soft);
        let half = width * 0.5;
        let low = plot.left + half;
        let center = x.clamp(low, (plot.right - half).max(low));
        let line = shape_line(window, &label, META, ctx.colors.soft);
        let _ = line.paint(
            point(center - half, plot.bottom + px(6.0)),
            px(META.line_height),
            TextAlign::Left,
            None,
            window,
            cx,
        );
    }
}

/// Picks indices spread evenly across `0..count`, at least `stride` apart, keeping
/// the first and the last.
pub(crate) fn even_spaced_indices(count: usize, stride: usize) -> Vec<usize> {
    if count == 0 {
        return Vec::new();
    }
    if count == 1 {
        return vec![0];
    }
    let stride = stride.max(1);
    let keep = ((count - 1) / stride + 1).clamp(2, count);
    (0..keep)
        .map(|step| ((step as f64 * (count - 1) as f64) / (keep - 1) as f64).round() as usize)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Figures group digits, show the asked decimals and keep the sign before the words.
    #[test]
    fn writes_figures() {
        let write = |value: f64, format: &FigureFormat| {
            format_figure_with(value, format, format.decimal_places())
        };
        let plain = FigureFormat::new();
        assert_eq!(write(12400.0, &plain), "12,400");
        assert_eq!(write(0.0, &plain), "0");
        assert_eq!(write(-1350.0, &plain), "-1,350");
        assert_eq!(write(1234567.891, &plain), "1,234,568");

        let money = FigureFormat::new().prefix("£").decimals(2);
        assert_eq!(write(4200.5, &money), "£4,200.50");
        assert_eq!(write(-1350.0, &money), "-£1,350.00");

        let percent = FigureFormat::new().suffix("%").decimals(1);
        assert_eq!(write(15.26, &percent), "15.3%");
        assert_eq!(
            write(15.0, &FigureFormat::new().suffix("%").decimals(5)),
            "15.00%"
        );
        assert_eq!(write(6.5, &FigureFormat::new().decimals(1)), "6.5");
    }

    /// When labels outnumber the room, the last ones that fit are kept.
    #[test]
    fn fitting_labels_keeps_the_last_ones_that_fit() {
        assert_eq!(fitting_labels(0, 212.0, 1.0), 0..0);
        assert_eq!(fitting_labels(60, 212.0, 1.0), 0..60);
        assert_eq!(fitting_labels(300, 212.0, 1.0), 88..300);
        assert_eq!(fitting_labels(300, 212.0, 2.0), 194..300);
        assert_eq!(fitting_labels(10, 5.5, 1.0), 5..10);
        assert_eq!(fitting_labels(10, 0.5, 1.0), 10..10);
        assert_eq!(fitting_labels(10, f32::NAN, 1.0), 10..10);
    }

    /// Small steps use enough decimals to tell the scale's lines apart, up to four.
    #[test]
    fn small_scale_steps_use_enough_decimals() {
        let format = FigureFormat::new();
        let small = build_scale(0.0, 0.004, true);
        assert_eq!(small.step_decimals, 3);
        let labels: Vec<String> = small
            .lines
            .iter()
            .map(|value| format_figure_with(*value, &format, small.step_decimals))
            .collect();
        let unique: std::collections::BTreeSet<&String> = labels.iter().collect();
        assert_eq!(unique.len(), labels.len());

        let tiny = build_scale(0.0, 0.0004, true);
        assert_eq!(tiny.step_decimals, 4);
        assert_eq!(format_figure_with(0.0001, &format, 4), "0.0001");
        assert_eq!(format_figure_with(-0.0002, &format, 4), "-0.0002");
        assert_eq!(build_scale(0.0, 0.000004, true).step_decimals, 4);
    }

    /// Labels left out for space are spread evenly and keep the first and the last.
    #[test]
    fn even_spaced_indices_keep_the_ends() {
        let picked = even_spaced_indices(40, 4);
        assert_eq!(picked.first(), Some(&0));
        assert_eq!(picked.last(), Some(&39));
        assert_eq!(picked.len(), 10);
        assert!(picked.windows(2).all(|pair| pair[1] - pair[0] >= 4));
        assert_eq!(even_spaced_indices(5, 20), vec![0, 4]);
        assert_eq!(even_spaced_indices(0, 1), Vec::<usize>::new());
    }

    /// Labels are left out evenly, keeping the first and the last, until none overlap.
    #[test]
    fn labels_are_left_out_evenly_and_keep_their_ends() {
        let centers = [0.0_f32, 15.0, 30.0, 45.0, 60.0];
        let widths = [20.0_f32; 5];
        let centers: Vec<Pixels> = centers.into_iter().map(px).collect();
        let widths: Vec<Pixels> = widths.into_iter().map(px).collect();
        assert_eq!(
            spread_label_indices(5, &centers, &widths, px(8.0_f32)),
            vec![0, 2, 4]
        );
        assert_eq!(
            spread_label_indices(1, &centers[..1], &widths[..1], px(8.0_f32)),
            vec![0]
        );
    }

    /// Scale lines are round values, cover the range and never number more than five.
    #[test]
    fn scale_lines_are_round_and_at_most_five() {
        let values = |min, max, include_zero| build_scale(min, max, include_zero).lines;
        assert_eq!(values(0.0, 0.0, true), vec![0.0, 1.0]);
        assert_eq!(values(0.0, 4.0, true), vec![0.0, 1.0, 2.0, 3.0, 4.0]);
        assert_eq!(
            values(-1350.0, 4200.0, true),
            vec![-2000.0, 0.0, 2000.0, 4000.0, 6000.0]
        );
        assert_eq!(
            values(6900.0, 12400.0, false),
            vec![6000.0, 8000.0, 10000.0, 12000.0, 14000.0]
        );
        assert_eq!(values(7.0, 7.0, false), vec![0.0, 2.0, 4.0, 6.0, 8.0]);
        assert_eq!(values(0.0, 22.0, true), vec![0.0, 10.0, 20.0, 30.0]);
        for (min, max, zero) in [
            (0.0, 0.0, true),
            (0.0, 4.0, true),
            (-1350.0, 4200.0, true),
            (6900.0, 12400.0, false),
            (7.0, 7.0, false),
            (0.0, 1240000.0, true),
        ] {
            let lines = values(min, max, zero);
            assert!(!lines.is_empty() && lines.len() <= 5);
        }
    }
}
