use blank_theme::ActiveTheme;
use gpui::{
    App, Bounds, Corners, CursorStyle, ElementId, Entity, Hitbox, HitboxBehavior, IntoElement,
    Pixels, Point, RenderOnce, SharedString, TextAlign, Window, canvas, div, fill, point,
    prelude::*, px, size,
};

use crate::charts::{
    ChartBox, ChartBoxRow, ChartMemory, ChartSeries, ChartTap, ChartTarget, DrawContext,
    FigureFormat, META, PlotArea, Scale, axis_labels, build_scale, draw_chart_box, draw_grid,
    draw_header, draw_no_data, draw_side_grid, draw_target_label, draw_target_line, draw_x_labels,
    ellipsize, even_spaced_indices, figure_text, format_figure_with, on_label_click, series_color,
    shape_line, slide_series, tap, target_row, text_on, text_width, track_pointer,
};

/// A bar chart: one group of bars per label, one bar per series in a group.
#[derive(IntoElement)]
pub struct BarChart {
    id: Option<ElementId>,
    title: SharedString,
    labels: Vec<SharedString>,
    series: Vec<ChartSeries>,
    format: FigureFormat,
    stacked: bool,
    sideways: bool,
    totals: Vec<Option<SharedString>>,
    target: Option<ChartTarget>,
    on_click: Option<ChartTap>,
}

impl BarChart {
    /// Creates a bar chart with a title.
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            id: None,
            title: title.into(),
            labels: Vec::new(),
            series: Vec::new(),
            format: FigureFormat::default(),
            stacked: false,
            sideways: false,
            totals: Vec::new(),
            target: None,
            on_click: None,
        }
    }

    /// Gives the chart its identity, so it can remember the label under the pointer.
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// Sets the labels along the bottom.
    pub fn labels(mut self, labels: impl IntoIterator<Item = impl Into<SharedString>>) -> Self {
        self.labels = labels.into_iter().map(Into::into).collect();
        self
    }

    /// Sets the series drawn in each group.
    pub fn series(mut self, series: impl IntoIterator<Item = ChartSeries>) -> Self {
        self.series = series.into_iter().collect();
        self
    }

    /// Sets how the chart writes its figures.
    pub fn format(mut self, format: FigureFormat) -> Self {
        self.format = format;
        self
    }

    /// Stacks the series of each label in one bar, when no value is below zero.
    pub fn stacked(mut self, stacked: bool) -> Self {
        self.stacked = stacked;
        self
    }

    /// Runs the bars sideways with the labels down the left side.
    pub fn sideways(mut self, sideways: bool) -> Self {
        self.sideways = sideways;
        self
    }

    /// Gives a ready-to-read total for each label, shown in the box when stacked.
    pub fn totals(mut self, totals: Vec<Option<SharedString>>) -> Self {
        self.totals = totals;
        self
    }

    /// Draws a dashed target line across the plot at the target's value.
    pub fn target(mut self, target: ChartTarget) -> Self {
        self.target = Some(target);
        self
    }

    /// Calls `handler` with a label's index when its column is clicked.
    pub fn on_click(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(tap(handler));
        self
    }
}

impl RenderOnce for BarChart {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors;
        let BarChart {
            id,
            title,
            labels,
            series,
            format,
            stacked,
            sideways,
            totals,
            target,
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
                        draw_bar_chart(
                            &ctx,
                            &title,
                            &labels,
                            &series,
                            stacked,
                            sideways,
                            &totals,
                            &hitbox,
                            &state,
                            target.as_ref(),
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

/// Draws a whole bar chart in `ctx.bounds`.
#[allow(clippy::too_many_arguments)]
fn draw_bar_chart(
    ctx: &DrawContext<'_>,
    title: &str,
    labels: &[SharedString],
    series: &[ChartSeries],
    stacked: bool,
    sideways: bool,
    total_texts: &[Option<SharedString>],
    hitbox: &Hitbox,
    state: &Entity<ChartMemory>,
    target: Option<&ChartTarget>,
    on_click: Option<ChartTap>,
    window: &mut Window,
    cx: &mut App,
) {
    let mut minimum = f64::INFINITY;
    let mut maximum = f64::NEG_INFINITY;
    let mut has_value = false;
    for item in series {
        for value in item.values.iter().take(labels.len()) {
            if value.is_finite() {
                has_value = true;
                minimum = minimum.min(*value);
                maximum = maximum.max(*value);
            }
        }
    }
    if !has_value || labels.is_empty() || series.is_empty() {
        draw_no_data(window, cx, ctx.bounds, title, ctx.colors);
        return;
    }
    let is_stacked = stacked
        && series.iter().all(|item| {
            item.values
                .iter()
                .take(labels.len())
                .all(|value| !value.is_finite() || *value >= 0.0)
        });
    let totals: Vec<f64> = (0..labels.len())
        .map(|index| {
            series
                .iter()
                .filter_map(|item| item.values.get(index).copied().filter(|v| v.is_finite()))
                .sum()
        })
        .collect();
    if is_stacked {
        minimum = 0.0;
        maximum = totals.iter().copied().fold(0.0, f64::max);
    }
    if let Some(target) = target
        && target.value.is_finite()
    {
        if target.value >= maximum {
            let span = (target.value - minimum).abs().max(1.0);
            maximum = target.value + span * 1e-6;
        }
        minimum = minimum.min(target.value);
    }
    let animated = slide_series(window, state, series, labels.len(), cx);
    let series: &[ChartSeries] = &animated;
    let totals: Vec<f64> = (0..labels.len())
        .map(|index| {
            series
                .iter()
                .filter_map(|item| item.values.get(index).copied().filter(|v| v.is_finite()))
                .sum()
        })
        .collect();

    let header_bottom = draw_header(window, cx, ctx.bounds, title, series, ctx.colors);
    let drawing_top = header_bottom + px(12.0);

    let scale = build_scale(minimum, maximum, true);
    if sideways {
        draw_sideways_bars(
            ctx,
            labels,
            series,
            &scale,
            is_stacked,
            &totals,
            total_texts,
            target,
            state,
            on_click,
            hitbox,
            drawing_top,
            window,
            cx,
        );
        return;
    }
    let axis = axis_labels(&scale, ctx.format, window, ctx.colors);
    let plot = PlotArea {
        left: ctx.bounds.left() + axis.width,
        right: ctx.bounds.right(),
        top: drawing_top,
        bottom: (ctx.bounds.bottom() - px(22.0)).max(drawing_top + px(1.0)),
    };
    draw_grid(window, cx, ctx, plot, &axis, &scale);
    let plot_width = (plot.right - plot.left).max(px(0.0));
    if plot_width <= px(0.0) {
        return;
    }

    let count = labels.len();
    let series_count = series.len();
    let width = f32::from(plot_width);
    let bar_count = if is_stacked { 1 } else { series_count };
    let pair_gap = if bar_count > 1 { 2.0_f32 } else { 0.0_f32 };
    let group_width_for =
        |bar: f32| bar * bar_count as f32 + pair_gap * bar_count.saturating_sub(1) as f32;
    let slots = 1.5 * count as f32 - 0.5;
    let max_group_width = width / slots;
    let fit_bar =
        (max_group_width - pair_gap * bar_count.saturating_sub(1) as f32) / bar_count as f32;
    let (bar_width, gap_in_group, group_width, group_step) = if fit_bar >= 2.0 {
        let bar = fit_bar.min(24.0);
        let group = group_width_for(bar);
        (bar, pair_gap, group, group * 1.5)
    } else {
        let bar = 2.0_f32;
        let step = width / count.max(1) as f32;
        let gap = if bar_count > 1 && group_width_for(bar) <= step {
            pair_gap
        } else {
            0.0_f32
        };
        let group = bar * bar_count as f32 + gap * bar_count.saturating_sub(1) as f32;
        (bar, gap, group, step)
    };
    let total_width = group_width + group_step * (count as f32 - 1.0);
    let start_x = plot.left + px((width - total_width) * 0.5);
    let zero_y = plot.y_for(0.0, &scale);
    let locate_plot = plot;
    let locate = move |position: Point<Pixels>| {
        if position.x < locate_plot.left
            || position.x > locate_plot.right
            || position.y < locate_plot.top
            || position.y > locate_plot.bottom
        {
            return None;
        }
        let margin = ((group_step - group_width) * 0.5).max(0.0);
        for local in 0..count {
            let group_x = start_x + px(local as f32 * group_step);
            let left = (group_x - px(margin)).max(locate_plot.left);
            let right = (group_x + px(group_width + margin)).min(locate_plot.right);
            if position.x >= left && position.x <= right {
                return Some(local);
            }
        }
        None
    };
    let clickable = on_click.is_some();
    track_pointer(window, state, locate);
    on_label_click(window, on_click.as_ref(), locate);
    let (hovered, pointer) = {
        let memory = state.read(cx);
        (memory.hovered, memory.pointer)
    };
    if clickable && hovered.is_some() && hitbox.is_hovered(window) {
        window.set_cursor_style(CursorStyle::PointingHand, hitbox);
    }
    if let Some(index) = hovered {
        let group_x = start_x + px(index as f32 * group_step);
        let margin = px(((group_step - group_width) * 0.5).max(0.0));
        let left = (group_x - margin).max(plot.left);
        let right = (group_x + px(group_width) + margin).min(plot.right);
        let bottom = if zero_y > plot.top {
            zero_y
        } else {
            plot.bottom
        };
        let wash = Bounds::new(
            point(left, plot.top),
            size(
                (right - left).max(px(0.0)),
                (bottom - plot.top).max(px(0.0)),
            ),
        );
        window.paint_quad(fill(wash, ctx.colors.hover));
    }
    let mut centers = Vec::with_capacity(count);
    for original_index in 0..count {
        let group_x = start_x + px(original_index as f32 * group_step);
        centers.push(group_x + px(group_width * 0.5));
        if is_stacked {
            let total = totals.get(original_index).copied().unwrap_or(0.0);
            if total <= 0.0 {
                continue;
            }
            let bar_height = (zero_y - plot.y_for(total, &scale)).max(px(0.0));
            let pieces: Vec<(usize, f64)> = series
                .iter()
                .enumerate()
                .filter_map(|(series_index, item)| {
                    let value = item.values.get(original_index).copied()?;
                    (value.is_finite() && value > 0.0).then_some((series_index, value))
                })
                .collect();
            if pieces.is_empty() || bar_height <= px(0.0) {
                continue;
            }
            let gap = px(if pieces.len() > 1 { 2.0 } else { 0.0 });
            let total_gaps = gap * pieces.len().saturating_sub(1) as f32;
            let available = (bar_height - total_gaps).max(px(0.0));
            let mut bottom = zero_y;
            for (piece_index, (series_index, value)) in pieces.iter().enumerate() {
                let height = available * (*value / total) as f32;
                let top = bottom - height;
                let is_top = piece_index + 1 == pieces.len();
                let radius = if is_top && bar_width >= 8.0 {
                    px(4.0_f32.min(f32::from(height) * 0.5))
                } else {
                    px(0.0)
                };
                let corners = Corners {
                    top_left: radius,
                    top_right: radius,
                    bottom_right: px(0.0),
                    bottom_left: px(0.0),
                };
                if height > px(0.0) {
                    let bar = Bounds::new(point(group_x, top), size(px(bar_width), height));
                    window.paint_quad(
                        fill(
                            bar,
                            series_color(ctx.colors, &series[*series_index], *series_index),
                        )
                        .corner_radii(corners),
                    );
                }
                bottom = top - gap;
            }
            continue;
        }
        for (series_index, item) in series.iter().enumerate() {
            let Some(value) = item.values.get(original_index).copied() else {
                continue;
            };
            if !value.is_finite() || value == 0.0 {
                continue;
            }
            let y = plot.y_for(value, &scale);
            let (top, bottom) = if y <= zero_y {
                (y, zero_y)
            } else {
                (zero_y, y)
            };
            let height = bottom - top;
            if height <= px(0.0) {
                continue;
            }
            let radius = px(if bar_width < 8.0 {
                0.0
            } else {
                4.0_f32.min(f32::from(height) * 0.5)
            });
            let corners = if value > 0.0 {
                Corners {
                    top_left: radius,
                    top_right: radius,
                    bottom_right: px(0.0),
                    bottom_left: px(0.0),
                }
            } else {
                Corners {
                    top_left: px(0.0),
                    top_right: px(0.0),
                    bottom_right: radius,
                    bottom_left: radius,
                }
            };
            let bar = Bounds::new(
                point(
                    group_x + px(series_index as f32 * (bar_width + gap_in_group)),
                    top,
                ),
                size(px(bar_width), height),
            );
            window.paint_quad(
                fill(bar, series_color(ctx.colors, item, series_index)).corner_radii(corners),
            );
        }
    }
    if let Some(target) = target {
        draw_target_line(window, plot, &scale, target, ctx.colors, false);
        draw_target_label(
            window, cx, plot, &scale, target, ctx.format, ctx.colors, false,
        );
    }
    if let (Some(pointer), Some(index)) = (pointer, hovered) {
        draw_bar_box(
            ctx,
            labels,
            series,
            index,
            pointer,
            is_stacked,
            &totals,
            total_texts,
            &scale,
            target,
            window,
            cx,
        );
    }
    draw_x_labels(
        window,
        cx,
        labels,
        &centers,
        plot,
        plot.bottom + px(6.0),
        ctx.colors,
    );
}

/// Draws the box under the pointer for the label at `index`.
#[allow(clippy::too_many_arguments)]
fn draw_bar_box(
    ctx: &DrawContext<'_>,
    labels: &[SharedString],
    series: &[ChartSeries],
    index: usize,
    pointer: Point<Pixels>,
    is_stacked: bool,
    totals: &[f64],
    total_texts: &[Option<SharedString>],
    scale: &Scale,
    target: Option<&ChartTarget>,
    window: &mut Window,
    cx: &mut App,
) {
    let mut rows: Vec<ChartBoxRow> = series
        .iter()
        .enumerate()
        .filter_map(|(series_index, item)| {
            let v = item.values.get(index).copied().filter(|v| v.is_finite())?;
            let color = Some(series_color(ctx.colors, item, series_index));
            Some((
                color,
                item.name.clone(),
                figure_text(item, index, v, ctx.format),
                None,
            ))
        })
        .collect();
    if is_stacked {
        let total = totals.get(index).copied().unwrap_or(0.0);
        let figure: SharedString = total_texts
            .get(index)
            .and_then(|text| text.clone())
            .unwrap_or_else(|| {
                let decimals = ctx.format.decimal_places().max(scale.step_decimals);
                format_figure_with(total, ctx.format, decimals).into()
            });
        rows.push((None, "Total".into(), figure, None));
    }
    if let Some(target) = target {
        rows.push(target_row(target, ctx.format, scale));
    }
    let content = ChartBox {
        label: labels.get(index).cloned(),
        rows,
    };
    draw_chart_box(window, cx, ctx.bounds, pointer, &content, ctx.colors);
}

/// Draws the sideways chart's label column and bottom scale.
#[allow(clippy::too_many_arguments)]
fn draw_sideways_bars(
    ctx: &DrawContext<'_>,
    labels: &[SharedString],
    series: &[ChartSeries],
    scale: &Scale,
    is_stacked: bool,
    totals: &[f64],
    total_texts: &[Option<SharedString>],
    target: Option<&ChartTarget>,
    state: &Entity<ChartMemory>,
    on_click: Option<ChartTap>,
    hitbox: &Hitbox,
    drawing_top: Pixels,
    window: &mut Window,
    cx: &mut App,
) {
    let max_label_width = (ctx.bounds.size.width * 0.4 - px(8.0)).max(px(0.0));
    let label_texts: Vec<SharedString> = labels
        .iter()
        .map(|label| ellipsize(window, label, max_label_width, META, ctx.colors.soft))
        .collect();
    let column_width = label_texts
        .iter()
        .map(|text| text_width(window, text, META, ctx.colors.soft))
        .fold(px(0.0), Pixels::max);
    let plot = PlotArea {
        left: ctx.bounds.left() + column_width + px(8.0),
        right: ctx.bounds.right(),
        top: drawing_top,
        bottom: (ctx.bounds.bottom() - px(22.0)).max(drawing_top + px(1.0)),
    };
    if plot.right <= plot.left {
        return;
    }
    draw_side_grid(window, cx, ctx, plot, scale);
    let count = labels.len();
    let row_height = f32::from(plot.bottom - plot.top) / count.max(1) as f32;
    let locate_plot = plot;
    let locate_left = ctx.bounds.left();
    let locate = move |position: Point<Pixels>| {
        if position.x < locate_left
            || position.x > locate_plot.right
            || position.y < locate_plot.top
            || position.y > locate_plot.bottom
            || row_height <= 0.0
        {
            return None;
        }
        let row = (f32::from(position.y - locate_plot.top) / row_height).floor() as usize;
        Some(row.min(count.saturating_sub(1)))
    };
    let clickable = on_click.is_some();
    track_pointer(window, state, locate);
    on_label_click(window, on_click.as_ref(), locate);
    let (hovered, pointer) = {
        let memory = state.read(cx);
        (memory.hovered, memory.pointer)
    };
    if clickable && hovered.is_some() && hitbox.is_hovered(window) {
        window.set_cursor_style(CursorStyle::PointingHand, hitbox);
    }
    if let Some(index) = hovered {
        let top = plot.top + px(row_height * index as f32);
        let bottom = if index + 1 == count {
            plot.bottom
        } else {
            plot.top + px(row_height * (index + 1) as f32)
        };
        let wash = Bounds::new(
            point(ctx.bounds.left(), top),
            size(
                (plot.right - ctx.bounds.left()).max(px(0.0)),
                (bottom - top).max(px(0.0)),
            ),
        );
        window.paint_quad(fill(wash, ctx.colors.hover));
    }
    let series_count = series.len();
    let bar_count = if is_stacked { 1 } else { series_count };
    let gap = if bar_count > 1 { 2.0 } else { 0.0 };
    let thickness = ((row_height * 0.7 - gap * bar_count.saturating_sub(1) as f32)
        / bar_count as f32)
        .clamp(0.0, 24.0);
    let zero_x = plot.x_for(0.0, scale);
    if thickness > 0.0 {
        let rounded = thickness >= 8.0;
        let group_height = thickness * bar_count as f32 + gap * bar_count.saturating_sub(1) as f32;
        for index in 0..count {
            let row_center = plot.top + px(row_height * (index as f32 + 0.5));
            if is_stacked {
                let total = totals.get(index).copied().unwrap_or(0.0);
                if total <= 0.0 {
                    continue;
                }
                let length = (plot.x_for(total, scale) - zero_x).max(px(0.0));
                let pieces: Vec<(usize, f64)> = series
                    .iter()
                    .enumerate()
                    .filter_map(|(series_index, item)| {
                        let value = item.values.get(index).copied()?;
                        (value.is_finite() && value > 0.0).then_some((series_index, value))
                    })
                    .collect();
                if pieces.is_empty() || length <= px(0.0) {
                    continue;
                }
                let piece_gap = px(if pieces.len() > 1 { 2.0 } else { 0.0 });
                let available =
                    (length - piece_gap * pieces.len().saturating_sub(1) as f32).max(px(0.0));
                let bar_top = row_center - px(thickness * 0.5);
                let mut cumulative = 0.0_f64;
                for (piece_index, (series_index, value)) in pieces.iter().enumerate() {
                    let offset = piece_gap * piece_index as f32;
                    let start = zero_x + offset + available * (cumulative / total) as f32;
                    cumulative += *value;
                    let end = zero_x + offset + available * (cumulative / total) as f32;
                    let width = end - start;
                    let is_top = piece_index + 1 == pieces.len();
                    let radius = if rounded && is_top {
                        px(4.0_f32.min(thickness * 0.5).min(f32::from(width) * 0.5))
                    } else {
                        px(0.0)
                    };
                    let corners = Corners {
                        top_left: px(0.0),
                        top_right: radius,
                        bottom_right: radius,
                        bottom_left: px(0.0),
                    };
                    if width > px(0.0) {
                        let bar = Bounds::new(point(start, bar_top), size(width, px(thickness)));
                        window.paint_quad(
                            fill(
                                bar,
                                series_color(ctx.colors, &series[*series_index], *series_index),
                            )
                            .corner_radii(corners),
                        );
                    }
                }
                continue;
            }
            let group_top = row_center - px(group_height * 0.5);
            for (series_index, item) in series.iter().enumerate() {
                let Some(value) = item.values.get(index).copied() else {
                    continue;
                };
                if !value.is_finite() || value == 0.0 {
                    continue;
                }
                let value_x = plot.x_for(value, scale);
                let (left, width) = if value > 0.0 {
                    (zero_x, value_x - zero_x)
                } else {
                    (value_x, zero_x - value_x)
                };
                if width <= px(0.0) {
                    continue;
                }
                let radius = if rounded {
                    px(4.0_f32.min(thickness * 0.5).min(f32::from(width) * 0.5))
                } else {
                    px(0.0)
                };
                let corners = if value > 0.0 {
                    Corners {
                        top_left: px(0.0),
                        top_right: radius,
                        bottom_right: radius,
                        bottom_left: px(0.0),
                    }
                } else {
                    Corners {
                        top_left: radius,
                        top_right: px(0.0),
                        bottom_right: px(0.0),
                        bottom_left: radius,
                    }
                };
                let bar = Bounds::new(
                    point(
                        left,
                        group_top + px(series_index as f32 * (thickness + gap)),
                    ),
                    size(width, px(thickness)),
                );
                window.paint_quad(
                    fill(bar, series_color(ctx.colors, item, series_index)).corner_radii(corners),
                );
            }
        }
    }
    let label_indices: Vec<usize> = if row_height < 16.0 {
        even_spaced_indices(count, (16.0 / row_height).ceil() as usize)
    } else {
        (0..count).collect()
    };
    if thickness > 0.0 && series.len() == 1 {
        let item = &series[0];
        let color = series_color(ctx.colors, item, 0);
        let gap = px(6.0);
        for index in 0..count {
            let Some(value) = item
                .values
                .get(index)
                .copied()
                .filter(|value| value.is_finite() && *value != 0.0)
            else {
                continue;
            };
            let value_x = plot.x_for(value, scale);
            let (bar_start, bar_end) = if value > 0.0 {
                (zero_x, value_x)
            } else {
                (value_x, zero_x)
            };
            if bar_end <= bar_start {
                continue;
            }
            let text = figure_text(item, index, value, ctx.format);
            let width = text_width(window, &text, META, ctx.colors.ink);
            let outside = if value > 0.0 {
                bar_end + gap
            } else {
                bar_end - gap - width
            };
            let fits = if value > 0.0 {
                outside + width <= plot.right
            } else {
                outside >= plot.left
            };
            let (text_x, ink) = if fits {
                (outside, ctx.colors.ink)
            } else if value > 0.0 {
                ((bar_end - gap - width).max(bar_start), text_on(color))
            } else {
                ((bar_start + gap).min(bar_end - width), text_on(color))
            };
            let row_center = plot.top + px(row_height * (index as f32 + 0.5));
            let line = shape_line(window, &text, META, ink);
            let _ = line.paint(
                point(text_x, row_center - px(META.line_height * 0.5)),
                px(META.line_height),
                TextAlign::Left,
                None,
                window,
                cx,
            );
        }
    }
    if let Some(target) = target {
        draw_target_line(window, plot, scale, target, ctx.colors, true);
        draw_target_label(
            window, cx, plot, scale, target, ctx.format, ctx.colors, true,
        );
    }
    for index in label_indices {
        let row_center = plot.top + px(row_height * (index as f32 + 0.5));
        let line = shape_line(window, &label_texts[index], META, ctx.colors.soft);
        let _ = line.paint(
            point(ctx.bounds.left(), row_center - px(META.line_height * 0.5)),
            px(META.line_height),
            TextAlign::Left,
            None,
            window,
            cx,
        );
    }
    if let (Some(pointer), Some(index)) = (pointer, hovered) {
        draw_bar_box(
            ctx,
            labels,
            series,
            index,
            pointer,
            is_stacked,
            totals,
            total_texts,
            scale,
            target,
            window,
            cx,
        );
    }
}
