use std::cmp::Ordering;

use blank_theme::ActiveTheme;
use gpui::{
    App, Bounds, CursorStyle, ElementId, Entity, FontWeight, Hitbox, HitboxBehavior, Hsla,
    IntoElement, Pixels, Point, RenderOnce, SharedString, TextAlign, Window, canvas, div, fill,
    point, prelude::*, px, size,
};

use crate::charts::{
    BODY, ChartBox, ChartBoxRow, ChartColor, ChartMemory, ChartSeries, ChartTap, ChartText,
    DrawContext, FigureFormat, META, draw_chart_box, draw_title, ellipsize, figure_text,
    on_label_click, shape_line, slide_values, tap, text_on, text_width, track_pointer,
};

/// A flat bar showing how a whole splits into parts, from the first series.
#[derive(IntoElement)]
pub struct ShareChart {
    id: Option<ElementId>,
    title: SharedString,
    labels: Vec<SharedString>,
    series: Vec<ChartSeries>,
    format: FigureFormat,
    colors: Vec<Option<ChartColor>>,
    on_click: Option<ChartTap>,
}

impl ShareChart {
    /// Creates a share chart with a title.
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            id: None,
            title: title.into(),
            labels: Vec::new(),
            series: Vec::new(),
            format: FigureFormat::default(),
            colors: Vec::new(),
            on_click: None,
        }
    }

    /// Gives the chart its identity, so it can remember the part under the pointer.
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// Sets the label of each part.
    pub fn labels(mut self, labels: impl IntoIterator<Item = impl Into<SharedString>>) -> Self {
        self.labels = labels.into_iter().map(Into::into).collect();
        self
    }

    /// Sets the series; the share chart uses the first one only.
    pub fn series(mut self, series: impl IntoIterator<Item = ChartSeries>) -> Self {
        self.series = series.into_iter().collect();
        self
    }

    /// Sets how the chart writes its figures.
    pub fn format(mut self, format: FigureFormat) -> Self {
        self.format = format;
        self
    }

    /// Sets the colour of each part, one for each label in the labels' order. A part
    /// without a named colour takes the next of the six, then grey.
    pub fn colors(mut self, colors: impl IntoIterator<Item = Option<ChartColor>>) -> Self {
        self.colors = colors.into_iter().collect();
        self
    }

    /// Calls `handler` with a label's index when its part is clicked.
    pub fn on_click(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(tap(handler));
        self
    }
}

impl RenderOnce for ShareChart {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors;
        let ShareChart {
            id,
            title,
            labels,
            series,
            format,
            colors: chosen,
            on_click,
        } = self;
        let key = id.unwrap_or_else(|| ElementId::from(title.clone()));
        let state = window.use_keyed_state(key, cx, |_, _| ChartMemory::default());
        div()
            .relative()
            .w_full()
            .h_full()
            .min_w_0()
            .min_h(px(160.0))
            .overflow_hidden()
            .child(
                canvas(
                    |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                    move |bounds, hitbox, window, cx| {
                        let ctx = DrawContext {
                            bounds,
                            colors: &colors,
                            format: &format,
                        };
                        draw_share_chart(
                            &ctx, &title, &labels, &series, &chosen, &state, &hitbox, on_click,
                            window, cx,
                        );
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .w_full()
                .h_full(),
            )
    }
}

/// One part shown in the bar and in its key.
struct SharePart {
    label: SharedString,
    value: f64,
    percent: u32,
    index: usize,
    shown: SharedString,
}

/// Whole percents of the values that add up to 100 exactly.
pub(crate) fn whole_percents(values: &[f64]) -> Vec<u32> {
    let total: f64 = values.iter().sum();
    if !total.is_finite() || total <= 0.0 {
        return vec![0; values.len()];
    }
    let exact: Vec<f64> = values.iter().map(|value| value / total * 100.0).collect();
    let mut floors: Vec<u32> = exact
        .iter()
        .map(|percent| percent.floor().max(0.0) as u32)
        .collect();
    let mut remaining = 100i64 - floors.iter().map(|&value| i64::from(value)).sum::<i64>();
    let mut order: Vec<usize> = (0..values.len()).collect();
    order.sort_by(|&a, &b| {
        let fraction_a = exact[a] - exact[a].floor();
        let fraction_b = exact[b] - exact[b].floor();
        fraction_b
            .partial_cmp(&fraction_a)
            .unwrap_or(Ordering::Equal)
            .then(a.cmp(&b))
    });
    if remaining > 0 && !order.is_empty() {
        let mut cursor = 0usize;
        while remaining > 0 {
            floors[order[cursor % order.len()]] += 1;
            cursor += 1;
            remaining -= 1;
        }
    } else if remaining < 0 && !order.is_empty() {
        let mut cursor = 0usize;
        let mut guard = 0usize;
        while remaining < 0 && guard < order.len() * 100 {
            let index = order[cursor % order.len()];
            if floors[index] > 0 {
                floors[index] -= 1;
                remaining += 1;
            }
            cursor += 1;
            guard += 1;
        }
    }
    floors
}

/// The height of the share bar.
const PART_HEIGHT: f32 = 28.0;
/// The gap between two parts of the bar.
const PART_GAP: f32 = 2.0;
/// The corner of a part of the bar.
const PART_CORNER: f32 = 3.0;
/// The side of a key square.
const KEY_SQUARE: f32 = 8.0;
/// The gap between a key square and its words.
const KEY_TEXT_GAP: f32 = 6.0;
/// The gap between two key entries.
const KEY_ENTRY_GAP: f32 = 14.0;
/// The colour of the part at `ordinal`, which stands at `label` in the labels' order:
/// the colour named for that label, or the next of the six, then grey.
pub(crate) fn share_color(
    colors: &blank_theme::ThemeColors,
    chosen: &[Option<ChartColor>],
    ordinal: usize,
    label: usize,
) -> Hsla {
    if let Some(Some(color)) = chosen.get(label) {
        return color.hsla(colors);
    }
    colors.chart.get(ordinal).copied().unwrap_or(colors.mid)
}

/// The percent text inside a part of the bar: 13/18 medium.
const PART_TEXT: ChartText = ChartText {
    size: 13.0,
    line_height: 18.0,
    weight: FontWeight::MEDIUM,
};

/// Draws a whole share chart in `ctx.bounds`.
#[allow(clippy::too_many_arguments)]
fn draw_share_chart(
    ctx: &DrawContext<'_>,
    title: &str,
    labels: &[SharedString],
    series: &[ChartSeries],
    chosen: &[Option<ChartColor>],
    state: &Entity<ChartMemory>,
    hitbox: &Hitbox,
    on_click: Option<ChartTap>,
    window: &mut Window,
    cx: &mut App,
) {
    let mut parts: Vec<SharePart> = Vec::new();
    if let Some(first) = series.first() {
        for (index, label) in labels.iter().enumerate() {
            let value = first.values.get(index).copied().unwrap_or(f64::NAN);
            if value.is_finite() && value > 0.0 {
                parts.push(SharePart {
                    label: label.clone(),
                    value,
                    percent: 0,
                    index,
                    shown: figure_text(first, index, value, ctx.format),
                });
            }
        }
    }
    let mut total: f64 = parts.iter().map(|part| part.value).sum();
    if !total.is_finite() || total <= 0.0 {
        parts.clear();
    }
    if !parts.is_empty() {
        let full: Vec<f64> = labels
            .iter()
            .enumerate()
            .map(|(index, _)| {
                series
                    .first()
                    .and_then(|first| first.values.get(index))
                    .copied()
                    .filter(|value| value.is_finite() && *value > 0.0)
                    .unwrap_or(0.0)
            })
            .collect();
        let shown = slide_values(window, state, &full, cx);
        for part in parts.iter_mut() {
            part.value = shown.get(part.index).copied().unwrap_or(part.value);
        }
        total = parts.iter().map(|part| part.value).sum();
        if total.is_finite() && total > 0.0 {
            let values: Vec<f64> = parts.iter().map(|part| part.value).collect();
            let percents = whole_percents(&values);
            for (part, percent) in parts.iter_mut().zip(percents) {
                part.percent = percent;
            }
        }
    }

    let title_bottom = draw_title(window, cx, ctx.bounds, title, ctx.colors);
    let room_width = ctx.bounds.size.width;
    if parts.is_empty() {
        let line = shape_line(window, "No data yet.", BODY, ctx.colors.soft);
        let _ = line.paint(
            point(ctx.bounds.left(), title_bottom + px(8.0)),
            px(BODY.line_height),
            TextAlign::Left,
            None,
            window,
            cx,
        );
        return;
    }

    let bar_top = title_bottom + px(14.0);
    let bar_bottom = bar_top + px(PART_HEIGHT);
    let gaps_total = PART_GAP * parts.len().saturating_sub(1) as f32;
    let usable_width = (room_width - px(gaps_total)).max(px(0.0));
    let mut hit_areas: Vec<(usize, Pixels, Pixels)> = Vec::new();
    let mut scan = ctx.bounds.left();
    for part in &parts {
        let fraction = if total > 0.0 {
            (part.value / total).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let width = px(f32::from(usable_width) * fraction);
        if width > px(0.0) {
            hit_areas.push((part.index, scan, scan + width));
        }
        scan += width + px(PART_GAP);
    }
    let locate = move |position: Point<Pixels>| {
        if position.y < bar_top || position.y > bar_bottom {
            return None;
        }
        hit_areas
            .iter()
            .find(|(_, left, right)| position.x >= *left && position.x <= *right)
            .map(|(index, _, _)| *index)
    };
    let clickable = on_click.is_some();
    track_pointer(window, state, locate.clone());
    on_label_click(window, on_click.as_ref(), locate);
    let mut left = ctx.bounds.left();
    for (index, part) in parts.iter().enumerate() {
        let fraction = if total > 0.0 {
            (part.value / total).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let width = px(f32::from(usable_width) * fraction);
        if width > px(0.0) {
            let fill_color = share_color(ctx.colors, chosen, index, part.index);
            let part_bounds = Bounds::new(point(left, bar_top), size(width, px(PART_HEIGHT)));
            window.paint_quad(fill(part_bounds, fill_color).corner_radii(px(PART_CORNER)));
            let text_color = text_on(fill_color);
            let label = format!("{}%", part.percent);
            let label_width = text_width(window, &label, PART_TEXT, text_color);
            if label_width + px(12.0) <= width {
                let line = shape_line(window, &label, PART_TEXT, text_color);
                let text_y = bar_top + px(((PART_HEIGHT - PART_TEXT.line_height) * 0.5).max(0.0));
                let _ = line.paint(
                    point(left + px(9.0), text_y),
                    px(PART_TEXT.line_height),
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }
        }
        left += width + px(PART_GAP);
    }

    let key_top = bar_top + px(PART_HEIGHT) + px(8.0);
    let entry_gap = px(KEY_ENTRY_GAP);
    let text_offset = px(KEY_SQUARE + KEY_TEXT_GAP);
    let mut x = ctx.bounds.left();
    let mut y = key_top;
    for (index, part) in parts.iter().enumerate() {
        let max_label = (room_width - text_offset).max(px(0.0));
        let name = ellipsize(window, &part.label, max_label, META, ctx.colors.soft);
        let width = text_offset + text_width(window, &name, META, ctx.colors.soft);
        if x > ctx.bounds.left() && x + width > ctx.bounds.right() {
            x = ctx.bounds.left();
            y += px(META.line_height);
        }
        let square_top = y + px(((META.line_height - KEY_SQUARE) * 0.5).max(0.0));
        window.paint_quad(
            fill(
                Bounds::new(point(x, square_top), size(px(KEY_SQUARE), px(KEY_SQUARE))),
                share_color(ctx.colors, chosen, index, part.index),
            )
            .corner_radii(px(2.0)),
        );
        let line = shape_line(window, &name, META, ctx.colors.soft);
        let _ = line.paint(
            point(x + text_offset, y),
            px(META.line_height),
            TextAlign::Left,
            None,
            window,
            cx,
        );
        x += width + entry_gap;
    }
    let (hovered, pointer) = {
        let memory = state.read(cx);
        (memory.hovered, memory.pointer)
    };
    if clickable && hovered.is_some() && hitbox.is_hovered(window) {
        window.set_cursor_style(CursorStyle::PointingHand, hitbox);
    }
    if let (Some(pointer), Some(hovered)) = (pointer, hovered)
        && let Some((ordinal, part)) = parts.iter().enumerate().find(|(_, p)| p.index == hovered)
    {
        let color = share_color(ctx.colors, chosen, ordinal, part.index);
        let note: SharedString = format!("{}%", part.percent).into();
        let rows: Vec<ChartBoxRow> = vec![(
            Some(color),
            part.label.clone(),
            part.shown.clone(),
            Some(note),
        )];
        let content = ChartBox { label: None, rows };
        draw_chart_box(window, cx, ctx.bounds, pointer, &content, ctx.colors);
    }
}
