use blank_theme::ActiveTheme;
use gpui::{
    App, Bounds, CursorStyle, ElementId, Entity, FontWeight, Hitbox, HitboxBehavior, Hsla,
    IntoElement, PathBuilder, Pixels, Point, RenderOnce, SharedString, TextAlign, Window, canvas,
    div, fill, point, prelude::*, px, size,
};

use crate::charts::{
    BODY, ChartBox, ChartBoxRow, ChartColor, ChartMemory, ChartSeries, ChartTap, ChartText,
    FigureFormat, META, draw_chart_box, draw_title, ellipsize, figure_text, format_figure_with,
    on_label_click, shape_line, slide_values, tap, text_width, track_pointer,
};
use crate::share_chart::{share_color, whole_percents};

const MAX_DIAMETER: f32 = 200.0;
const MIN_BAND: f32 = 14.0;
const STACK_WIDTH: f32 = 360.0;
const STACK_GAP: f32 = 12.0;
const KEY_GAP: f32 = 20.0;
const KEY_SQUARE: f32 = 8.0;
const KEY_SQUARE_GAP: f32 = 6.0;
const KEY_COLUMN_GAP: f32 = 12.0;
const KEY_ROW: f32 = META.line_height;
const TOTAL_TEXT: ChartText = ChartText {
    size: 20.0,
    line_height: 26.0,
    weight: FontWeight::MEDIUM,
};

/// A ring showing how a whole splits into parts, from the first series.
#[derive(IntoElement)]
pub struct RingChart {
    id: Option<ElementId>,
    title: SharedString,
    labels: Vec<SharedString>,
    series: Vec<ChartSeries>,
    format: FigureFormat,
    colors: Vec<Option<ChartColor>>,
    total: Option<SharedString>,
    on_click: Option<ChartTap>,
}

impl RingChart {
    /// Creates a ring chart with a title.
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            id: None,
            title: title.into(),
            labels: Vec::new(),
            series: Vec::new(),
            format: FigureFormat::default(),
            colors: Vec::new(),
            total: None,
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

    /// Sets the series; the ring chart uses the first one only.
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

    /// Gives the total shown in the middle, ready to read.
    pub fn total(mut self, total: impl Into<SharedString>) -> Self {
        self.total = Some(total.into());
        self
    }

    /// Calls `handler` with a label's index when its part is clicked.
    pub fn on_click(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(tap(handler));
        self
    }
}

impl RenderOnce for RingChart {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors;
        let RingChart {
            id,
            title,
            labels,
            series,
            format,
            colors: chosen,
            total,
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
                        draw_ring_chart(
                            &colors,
                            bounds,
                            &title,
                            &labels,
                            &series,
                            &format,
                            &chosen,
                            total.as_deref(),
                            &state,
                            &hitbox,
                            on_click,
                            window,
                            cx,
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

/// One part shown in the ring and in its key.
struct RingPart {
    label: SharedString,
    value: f64,
    percent: u32,
    index: usize,
    shown: SharedString,
    color: Hsla,
    start: f32,
    span: f32,
}

/// Draws a whole ring chart in `bounds`.
#[allow(clippy::too_many_arguments)]
fn draw_ring_chart(
    colors: &blank_theme::ThemeColors,
    bounds: Bounds<Pixels>,
    title: &str,
    labels: &[SharedString],
    series: &[ChartSeries],
    format: &FigureFormat,
    chosen: &[Option<ChartColor>],
    ready_total: Option<&str>,
    state: &Entity<ChartMemory>,
    hitbox: &Hitbox,
    on_click: Option<ChartTap>,
    window: &mut Window,
    cx: &mut App,
) {
    let mut parts: Vec<RingPart> = Vec::new();
    if let Some(first) = series.first() {
        for (index, label) in labels.iter().enumerate() {
            let value = first.values.get(index).copied().unwrap_or(f64::NAN);
            if value.is_finite() && value > 0.0 {
                parts.push(RingPart {
                    label: label.clone(),
                    value,
                    percent: 0,
                    index,
                    shown: figure_text(first, index, value, format),
                    color: share_color(colors, chosen, parts.len(), index),
                    start: 0.0,
                    span: 0.0,
                });
            }
        }
    }
    let mut total: f64 = parts.iter().map(|part| part.value).sum();
    if !total.is_finite() || total <= 0.0 {
        parts.clear();
    }
    let title_bottom = draw_title(window, cx, bounds, title, colors);
    if parts.is_empty() {
        let line = shape_line(window, "No data yet.", BODY, colors.soft);
        let _ = line.paint(
            point(bounds.left(), title_bottom + px(8.0)),
            px(BODY.line_height),
            TextAlign::Left,
            None,
            window,
            cx,
        );
        return;
    }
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
        for (part, percent) in parts.iter_mut().zip(whole_percents(&values)) {
            part.percent = percent;
        }
    }
    let room_height = f32::from((bounds.bottom() - title_bottom).max(px(0.0)));
    let room_width = f32::from(bounds.size.width.max(px(0.0)));
    let stacked = room_width < STACK_WIDTH;
    let key_height = parts.len() as f32 * KEY_ROW;
    let diameter = if stacked {
        (room_height - key_height - STACK_GAP)
            .min(MAX_DIAMETER)
            .min(room_width)
            .max(0.0)
    } else {
        room_height.min(MAX_DIAMETER).min(room_width).max(0.0)
    };
    let group_height = if stacked {
        diameter + STACK_GAP + key_height
    } else {
        diameter.max(key_height)
    };
    let group_top = f32::from(title_bottom) + ((room_height - group_height) * 0.5).max(0.0);
    let ring_top = if stacked {
        group_top
    } else {
        group_top + (group_height - diameter) * 0.5
    };
    let center_x = if stacked {
        f32::from(bounds.left()) + room_width * 0.5
    } else {
        f32::from(bounds.left()) + diameter * 0.5
    };
    let center_y = ring_top + diameter * 0.5;
    let outer = diameter * 0.5;
    let band = (diameter / 6.0).max(MIN_BAND).min(outer);
    let radius = (outer - band * 0.5).max(0.0);
    let count = parts.len() as f32;
    let gap = if count >= 2.0 && radius > 0.0 {
        2.0 / radius
    } else {
        0.0
    };
    let usable = (std::f32::consts::TAU - gap * count).max(0.0);
    let mut spans: Vec<(usize, f32, f32)> = Vec::with_capacity(parts.len());
    let mut cursor = gap * 0.5;
    for part in &mut parts {
        let span = if total > 0.0 {
            (part.value / total) as f32 * usable
        } else {
            0.0
        };
        part.start = cursor;
        part.span = span;
        spans.push((part.index, cursor, cursor + span));
        cursor += span + gap;
    }
    let pct_texts: Vec<SharedString> = parts
        .iter()
        .map(|part| format!("{}%", part.percent).into())
        .collect();
    let fig_width = parts
        .iter()
        .map(|part| text_width(window, &part.shown, META, colors.ink))
        .fold(px(0.0), Pixels::max);
    let pct_width = pct_texts
        .iter()
        .map(|text| text_width(window, text, META, colors.soft))
        .fold(px(0.0), Pixels::max);
    let text_offset = px(KEY_SQUARE + KEY_SQUARE_GAP);
    let col_gap = px(KEY_COLUMN_GAP);
    let key_at = if stacked {
        bounds.left()
    } else {
        bounds.left() + px(diameter) + px(KEY_GAP)
    };
    let available = if stacked {
        bounds.size.width
    } else {
        (bounds.right() - key_at).max(px(0.0))
    };
    let fixed = text_offset + col_gap + fig_width + col_gap + pct_width;
    let label_max = (available - fixed).max(px(0.0));
    let names: Vec<SharedString> = parts
        .iter()
        .map(|part| ellipsize(window, &part.label, label_max, META, colors.soft))
        .collect();
    let name_width = names
        .iter()
        .map(|name| text_width(window, name, META, colors.soft))
        .fold(px(0.0), Pixels::max);
    let block_width = fixed + name_width;
    let key_left = if stacked {
        bounds.left() + ((bounds.size.width - block_width) * 0.5).max(px(0.0))
    } else {
        key_at
    };
    let label_left = key_left + text_offset;
    let fig_left = label_left + name_width + col_gap;
    let pct_left = fig_left + fig_width + col_gap;
    let key_top = if stacked {
        px(ring_top + diameter + STACK_GAP)
    } else {
        px(group_top + (group_height - key_height) * 0.5)
    };
    let key_rows: Vec<(usize, Pixels, Pixels, Pixels)> = parts
        .iter()
        .enumerate()
        .map(|(ordinal, part)| {
            (
                part.index,
                key_left - px(6.0),
                key_top + px(ordinal as f32 * KEY_ROW),
                block_width + px(12.0),
            )
        })
        .collect();
    let locate = move |position: Point<Pixels>| -> Option<usize> {
        let x = f32::from(position.x);
        let y = f32::from(position.y);
        for &(index, left, top, width) in &key_rows {
            let (left, top, width) = (f32::from(left), f32::from(top), f32::from(width));
            if x >= left && x <= left + width && y >= top && y <= top + KEY_ROW {
                return Some(index);
            }
        }
        let (dx, dy) = (x - center_x, y - center_y);
        let distance = (dx * dx + dy * dy).sqrt();
        if distance < radius - band * 0.5 - 0.5 || distance > radius + band * 0.5 + 2.5 {
            return None;
        }
        let angle = dx.atan2(-dy).rem_euclid(std::f32::consts::TAU);
        spans
            .iter()
            .find(|(_, start, end)| angle >= *start && angle <= *end)
            .map(|(index, _, _)| *index)
    };
    let clickable = on_click.is_some();
    track_pointer(window, state, locate.clone());
    on_label_click(window, on_click.as_ref(), locate);
    let (hovered, pointer) = {
        let memory = state.read(cx);
        (memory.hovered, memory.pointer)
    };
    if clickable && hovered.is_some() && hitbox.is_hovered(window) {
        window.set_cursor_style(CursorStyle::PointingHand, hitbox);
    }
    let hovered_ordinal =
        hovered.and_then(|index| parts.iter().position(|part| part.index == index));
    for (ordinal, part) in parts.iter().enumerate() {
        if part.span <= 0.0 {
            continue;
        }
        let (part_radius, part_band) = if hovered_ordinal == Some(ordinal) {
            (radius + 1.0, band + 2.0)
        } else {
            (radius, band)
        };
        if let Some(path) = ring_part_path(
            center_x,
            center_y,
            part_radius,
            part_band,
            part.start,
            part.start + part.span,
        ) {
            window.paint_path(path, part.color);
        }
    }

    for (ordinal, part) in parts.iter().enumerate() {
        let y = key_top + px(ordinal as f32 * KEY_ROW);
        if hovered_ordinal == Some(ordinal) {
            let wash = Bounds::new(
                point(key_left - px(6.0), y - px(2.0)),
                size(block_width + px(12.0), px(KEY_ROW + 4.0)),
            );
            window.paint_quad(fill(wash, colors.hover).corner_radii(px(4.0)));
        }
        let square_top = y + px(((KEY_ROW - KEY_SQUARE) * 0.5).max(0.0));
        window.paint_quad(
            fill(
                Bounds::new(
                    point(key_left, square_top),
                    size(px(KEY_SQUARE), px(KEY_SQUARE)),
                ),
                part.color,
            )
            .corner_radii(px(2.0)),
        );
        let name_line = shape_line(window, &names[ordinal], META, colors.soft);
        let _ = name_line.paint(
            point(label_left, y),
            px(META.line_height),
            TextAlign::Left,
            None,
            window,
            cx,
        );
        let fig_line = shape_line(window, &part.shown, META, colors.ink);
        let _ = fig_line.paint(
            point(fig_left, y),
            px(META.line_height),
            TextAlign::Right,
            Some(fig_width),
            window,
            cx,
        );
        let pct_line = shape_line(window, &pct_texts[ordinal], META, colors.soft);
        let _ = pct_line.paint(
            point(pct_left, y),
            px(META.line_height),
            TextAlign::Right,
            Some(pct_width),
            window,
            cx,
        );
    }

    let total_text: SharedString = match ready_total {
        Some(text) => text.to_owned().into(),
        None => format_figure_with(total, format, format.decimal_places()).into(),
    };
    let series_name = series.first().map(|item| item.name.as_ref()).unwrap_or("");
    let inner_radius = (radius - band * 0.5).max(0.0);
    let name_max = px(inner_radius * 2.0 * 0.86);
    let name: Option<SharedString> = if series_name.is_empty() {
        None
    } else {
        let cut = ellipsize(window, series_name, name_max, META, colors.soft);
        (!cut.is_empty()).then_some(cut)
    };
    let total_width = text_width(window, &total_text, TOTAL_TEXT, colors.ink);
    let total_line = px(TOTAL_TEXT.line_height);
    let name_gap = if name.is_some() { px(2.0) } else { px(0.0) };
    let name_line = if name.is_some() {
        px(META.line_height)
    } else {
        px(0.0)
    };
    let block_top = px(center_y) - (total_line + name_gap + name_line) * 0.5;
    let shaped_total = shape_line(window, &total_text, TOTAL_TEXT, colors.ink);
    let _ = shaped_total.paint(
        point(px(center_x) - total_width * 0.5, block_top),
        total_line,
        TextAlign::Left,
        None,
        window,
        cx,
    );
    if let Some(name) = name {
        let name_width = text_width(window, &name, META, colors.soft);
        let shaped_name = shape_line(window, &name, META, colors.soft);
        let _ = shaped_name.paint(
            point(
                px(center_x) - name_width * 0.5,
                block_top + total_line + name_gap,
            ),
            px(META.line_height),
            TextAlign::Left,
            None,
            window,
            cx,
        );
    }
    if let (Some(pointer), Some(ordinal)) = (pointer, hovered_ordinal) {
        let part = &parts[ordinal];
        let note: SharedString = format!("{}%", part.percent).into();
        let rows: Vec<ChartBoxRow> = vec![(
            Some(part.color),
            part.label.clone(),
            part.shown.clone(),
            Some(note),
        )];
        let content = ChartBox { label: None, rows };
        draw_chart_box(window, cx, bounds, pointer, &content, colors);
    }
}

/// A point on a circle, clockwise from the top.
fn ring_point(center_x: f32, center_y: f32, radius: f32, angle: f32) -> Point<Pixels> {
    point(
        px(center_x + radius * angle.sin()),
        px(center_y - radius * angle.cos()),
    )
}

/// The stroked path of one ring part, clockwise from the top between `start` and `end`.
fn ring_part_path(
    center_x: f32,
    center_y: f32,
    radius: f32,
    band: f32,
    start: f32,
    end: f32,
) -> Option<gpui::Path> {
    if end <= start || radius <= 0.0 {
        return None;
    }
    let mut builder = PathBuilder::stroke(px(band));
    builder.move_to(ring_point(center_x, center_y, radius, start));
    let sweep = end - start;
    let at = |angle: f32| ring_point(center_x, center_y, radius, angle);
    let radii = point(px(radius), px(radius));
    if sweep > std::f32::consts::PI {
        builder.arc_to(radii, px(0.0), false, true, at(start + sweep * 0.5));
    }
    builder.arc_to(radii, px(0.0), false, true, at(end));
    if sweep >= std::f32::consts::TAU - 1e-4 {
        builder.close();
    }
    builder.build().ok()
}
