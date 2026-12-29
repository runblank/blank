use blank_theme::ActiveTheme;
use gpui::{
    App, Bounds, CursorStyle, ElementId, Entity, Hitbox, HitboxBehavior, IntoElement, LineCap,
    LineJoin, PathBuilder, PathStyle, Pixels, Point, RenderOnce, SharedString, StrokeOptions,
    Window, canvas, div, fill, point, prelude::*, px, size,
};

use crate::charts::{
    ChartBox, ChartBoxRow, ChartMemory, ChartSeries, ChartTap, ChartTarget, DrawContext,
    FigureFormat, PlotArea, axis_labels, build_scale, draw_chart_box, draw_grid, draw_header,
    draw_no_data, draw_target_label, draw_target_line, draw_x_labels, fitting_labels,
    format_figure_with, on_label_click, series_color, slide_series, tap, target_row, track_pointer,
};

/// A line chart: one line per series through its values in label order.
#[derive(IntoElement)]
pub struct LineChart {
    id: Option<ElementId>,
    title: SharedString,
    labels: Vec<SharedString>,
    series: Vec<ChartSeries>,
    format: FigureFormat,
    target: Option<ChartTarget>,
    on_click: Option<ChartTap>,
}

impl LineChart {
    /// Creates a line chart with a title.
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            id: None,
            title: title.into(),
            labels: Vec::new(),
            series: Vec::new(),
            format: FigureFormat::default(),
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

    /// Sets the series drawn as lines.
    pub fn series(mut self, series: impl IntoIterator<Item = ChartSeries>) -> Self {
        self.series = series.into_iter().collect();
        self
    }

    /// Sets how the chart writes its figures.
    pub fn format(mut self, format: FigureFormat) -> Self {
        self.format = format;
        self
    }

    /// Draws a dashed target line across the plot at the target's value.
    pub fn target(mut self, target: ChartTarget) -> Self {
        self.target = Some(target);
        self
    }

    /// Calls `handler` with a label's index when its nearest point is clicked.
    pub fn on_click(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(tap(handler));
        self
    }
}

impl RenderOnce for LineChart {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors;
        let LineChart {
            id,
            title,
            labels,
            series,
            format,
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
                        draw_line_chart(
                            &ctx,
                            &title,
                            &labels,
                            &series,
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

/// Draws a whole line chart in `ctx.bounds`.
#[allow(clippy::too_many_arguments)]
fn draw_line_chart(
    ctx: &DrawContext<'_>,
    title: &str,
    labels: &[SharedString],
    series: &[ChartSeries],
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

    let header_bottom = draw_header(window, cx, ctx.bounds, title, series, ctx.colors);
    let drawing_top = header_bottom + px(12.0);

    let scale = build_scale(minimum, maximum, false);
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
    if let Some(target) = target {
        draw_target_line(window, plot, &scale, target, ctx.colors, false);
    }

    let count = labels.len();
    let width = f32::from(plot_width);
    let inset = px(4.0_f32.min(width * 0.5));
    let usable = (plot_width - inset * 2.0).max(px(0.0));
    let visible = fitting_labels(count, f32::from(usable) + 1.0, 1.0);
    let visible_count = visible.len();
    if visible_count == 0 {
        return;
    }
    let xs: Vec<Pixels> = if visible_count == 1 {
        vec![plot.left + plot_width * 0.5]
    } else {
        (0..visible_count)
            .map(|index| {
                let fraction = index as f32 / (visible_count - 1) as f32;
                plot.left + inset + usable * fraction
            })
            .collect()
    };
    let locate_xs = xs.clone();
    let locate_plot = plot;
    let first = visible.start;
    let locate = move |position: Point<Pixels>| {
        if position.x < locate_plot.left
            || position.x > locate_plot.right
            || position.y < locate_plot.top
            || position.y > locate_plot.bottom
        {
            return None;
        }
        let mut nearest = 0usize;
        let mut distance = (position.x - locate_xs[0]).abs();
        for (index, x) in locate_xs.iter().enumerate().skip(1) {
            let next = (position.x - *x).abs();
            if next < distance {
                distance = next;
                nearest = index;
            }
        }
        Some(first + nearest)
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
    for (series_index, item) in series.iter().enumerate() {
        let color = series_color(ctx.colors, item, series_index);
        let mut builder =
            PathBuilder::stroke(px(2.0)).with_style(PathStyle::Stroke(StrokeOptions {
                line_width: 2.0,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Default::default()
            }));
        let mut started = false;
        for (local_index, x) in xs.iter().copied().enumerate() {
            let index = visible.start + local_index;
            let value = item
                .values
                .get(index)
                .copied()
                .filter(|value| value.is_finite());
            if let Some(value) = value {
                let position = point(x, plot.y_for(value, &scale));
                if started {
                    builder.line_to(position);
                } else {
                    builder.move_to(position);
                    started = true;
                }
            } else {
                started = false;
            }
        }
        if let Ok(path) = builder.build() {
            window.paint_path(path, color);
        }
        if series_index == 0 {
            for (local_index, x) in xs.iter().copied().enumerate().rev() {
                let index = visible.start + local_index;
                let Some(value) = item
                    .values
                    .get(index)
                    .copied()
                    .filter(|value| value.is_finite())
                else {
                    continue;
                };
                let y = plot.y_for(value, &scale);
                let outer = Bounds::new(point(x - px(6.0), y - px(6.0)), size(px(12.0), px(12.0)));
                window.paint_quad(fill(outer, ctx.colors.bg).corner_radii(px(6.0)));
                let inner = Bounds::new(point(x - px(4.0), y - px(4.0)), size(px(8.0), px(8.0)));
                window.paint_quad(fill(inner, color).corner_radii(px(4.0)));
                break;
            }
        }
    }
    if let Some(target) = target {
        draw_target_label(
            window, cx, plot, &scale, target, ctx.format, ctx.colors, false,
        );
    }
    if let Some(local) = hovered
        .and_then(|index| index.checked_sub(visible.start))
        .filter(|index| *index < visible_count)
    {
        let x = xs[local];
        let hairline = Bounds::new(
            point(x - px(0.5), plot.top),
            size(px(1.0), (plot.bottom - plot.top).max(px(0.0))),
        );
        window.paint_quad(fill(hairline, ctx.colors.edge));
        let index = visible.start + local;
        for (series_index, item) in series.iter().enumerate() {
            let Some(value) = item
                .values
                .get(index)
                .copied()
                .filter(|value| value.is_finite())
            else {
                continue;
            };
            let y = plot.y_for(value, &scale);
            let outer = Bounds::new(point(x - px(6.0), y - px(6.0)), size(px(12.0), px(12.0)));
            window.paint_quad(fill(outer, ctx.colors.bg).corner_radii(px(6.0)));
            let inner = Bounds::new(point(x - px(4.0), y - px(4.0)), size(px(8.0), px(8.0)));
            window.paint_quad(
                fill(inner, series_color(ctx.colors, item, series_index)).corner_radii(px(4.0)),
            );
        }
        if let Some(pointer) = pointer {
            let fmt = ctx.format;
            let mut rows: Vec<ChartBoxRow> = series
                .iter()
                .enumerate()
                .filter_map(|(series_index, item)| {
                    let v = item.values.get(index).copied().filter(|v| v.is_finite())?;
                    let shown = item.shown.as_ref().and_then(|s| s.get(index));
                    let figure = match shown.and_then(|text| text.as_ref()) {
                        Some(text) => text.clone(),
                        None => format_figure_with(v, fmt, fmt.decimal_places()).into(),
                    };
                    let color = Some(series_color(ctx.colors, item, series_index));
                    Some((color, item.name.clone(), figure, None))
                })
                .collect();
            if let Some(target) = target {
                rows.push(target_row(target, ctx.format, &scale));
            }
            let content = ChartBox {
                label: labels.get(index).cloned(),
                rows,
            };
            draw_chart_box(window, cx, ctx.bounds, pointer, &content, ctx.colors);
        }
    }
    draw_x_labels(
        window,
        cx,
        &labels[visible],
        &xs,
        plot,
        plot.bottom + px(6.0),
        ctx.colors,
    );
}
