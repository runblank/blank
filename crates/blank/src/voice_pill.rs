use std::time::Duration;

use blank_theme::{ActiveTheme, ThemeColors};
use blank_ui::motion::{Leave, OPEN, Side};
use blank_ui::sizes::CORNER_CONTAINER;
use blank_ui::{Button, TextStyles};
use gpui::{
    App, BoxShadow, ClickEvent, Context, EventEmitter, Hsla, IntoElement, Path, PathBuilder,
    Pixels, Point, Render, SharedString, Task, Window, canvas, div, fill, point, prelude::*, px,
    size,
};

/// How often the wave takes a new level.
const STEP: Duration = Duration::from_millis(32);
/// The most levels the wave remembers.
const MAX_LEVELS: usize = 200;

/// The width and height of the wave while listening.
const WAVE_WIDTH: f32 = 192.0;
const WAVE_HEIGHT: f32 = 22.0;
/// The width and height of the wave while getting a language ready.
const NARROW_WIDTH: f32 = 116.0;
const NARROW_HEIGHT: f32 = 20.0;
/// The width of a wave bar.
const BAR_WIDTH: f32 = 2.0;

/// Blank may not use the microphone, or there is none.
pub const MICROPHONE_OFF: &str = "The microphone is off for Blank.";
/// The words an off microphone message shows on the Mac.
#[cfg(target_os = "macos")]
pub const SETTINGS_LABEL: &str = "Open System Settings";
/// The words an off microphone message shows off the Mac.
#[cfg(not(target_os = "macos"))]
pub const SETTINGS_LABEL: &str = "Open Settings";

/// What the pill shows.
#[derive(Clone, PartialEq)]
pub enum VoicePillState {
    /// The pill is not shown.
    Hidden,
    /// The wave moves while the person talks.
    Listening,
    /// The wave is narrower and a ring fills as the language's file downloads.
    GettingLanguage {
        language: SharedString,
        progress: f32,
    },
    /// The wave is at half strength until the last words are in.
    Stopping,
    /// The microphone is off for Blank.
    MicOff,
    /// The language's file did not download.
    DownloadFailed { language: SharedString },
}

/// What the pill tells the window.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum VoicePillEvent {
    /// The settings button of the off microphone message was clicked.
    OpenSettings,
    /// The try-again button of the download message was clicked.
    TryAgain,
}

/// The wave and messages that float above the bar while speaking.
pub struct VoicePill {
    state: VoicePillState,
    /// The state to draw while the pill fades away.
    shown: VoicePillState,
    levels: Vec<f32>,
    current_level: f32,
    timer: Option<Task<()>>,
    leave: Leave<()>,
}

impl VoicePill {
    pub fn new(_window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            state: VoicePillState::Hidden,
            shown: VoicePillState::Hidden,
            levels: Vec::new(),
            current_level: 0.0,
            timer: None,
            leave: Leave::new().appearing(Side::Below, 6.0, OPEN),
        }
    }

    /// The state the pill is in.
    pub fn state(&self) -> &VoicePillState {
        &self.state
    }

    /// Whether the pill shows a message with a button.
    pub fn is_message(&self) -> bool {
        matches!(
            self.state,
            VoicePillState::MicOff | VoicePillState::DownloadFailed { .. }
        )
    }

    /// Changes what the pill shows.
    pub fn set_state(&mut self, state: VoicePillState, cx: &mut Context<Self>) {
        if self.state == state {
            return;
        }
        let visible = !matches!(state, VoicePillState::Hidden);
        if visible {
            self.shown = state.clone();
            self.leave.show(());
        } else {
            self.leave.close(cx);
        }
        self.state = state;
        if self.wave_moves() {
            self.start_timer(cx);
        } else {
            self.timer = None;
        }
        cx.notify();
    }

    /// Tells the wave the microphone's level now, from 0 to 1.
    pub fn set_level(&mut self, level: f32) {
        self.current_level = level.clamp(0.0, 1.0);
    }

    /// Replaces the recent levels the wave shows, newest last.
    pub fn set_levels(&mut self, levels: &[f32], cx: &mut Context<Self>) {
        self.levels = levels.iter().map(|level| level.clamp(0.0, 1.0)).collect();
        cx.notify();
    }

    /// Changes how far the language's file has downloaded, from 0 to 1.
    pub fn set_progress(&mut self, progress: f32, cx: &mut Context<Self>) {
        if let VoicePillState::GettingLanguage {
            progress: shown, ..
        } = &mut self.state
        {
            *shown = progress.clamp(0.0, 1.0);
            if let VoicePillState::GettingLanguage { progress, .. } = &mut self.shown {
                *progress = *shown;
            }
            cx.notify();
        }
    }

    fn wave_moves(&self) -> bool {
        matches!(
            self.state,
            VoicePillState::Listening | VoicePillState::GettingLanguage { .. }
        )
    }

    fn start_timer(&mut self, cx: &mut Context<Self>) {
        if self.timer.is_some() {
            return;
        }
        self.timer = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(STEP).await;
                let keep = this.update(cx, |this, cx| {
                    if !this.wave_moves() {
                        return false;
                    }
                    this.levels.push(this.current_level);
                    if this.levels.len() > MAX_LEVELS {
                        let drop = this.levels.len() - MAX_LEVELS;
                        this.levels.drain(0..drop);
                    }
                    cx.notify();
                    true
                });
                if !matches!(keep, Ok(true)) {
                    break;
                }
            }
        }));
    }
}

impl EventEmitter<VoicePillEvent> for VoicePill {}

impl Render for VoicePill {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self.shown.clone();
        let levels = self.levels.clone();
        let colors = cx.theme().colors;
        let max_width = (f32::from(window.viewport_size().width) - 32.0).max(0.0);
        let open_settings = cx.listener(|_, _, _, cx| cx.emit(VoicePillEvent::OpenSettings));
        let try_again = cx.listener(|_, _, _, cx| cx.emit(VoicePillEvent::TryAgain));
        let content = pill_element(&shown, &levels, colors, max_width, open_settings, try_again);
        let leave = self
            .leave
            .draw(("voice-pill", 0usize), Side::Below, move |_, _| {
                div().child(content)
            });

        div().children(leave)
    }
}

fn pill_element(
    state: &VoicePillState,
    levels: &[f32],
    colors: ThemeColors,
    max_width: f32,
    open_settings: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    try_again: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let body: gpui::AnyElement = match state {
        VoicePillState::Hidden => return div(),
        VoicePillState::Listening => {
            wave(WAVE_WIDTH, WAVE_HEIGHT, levels, colors.ink, 1.0).into_any_element()
        }
        VoicePillState::Stopping => {
            wave(WAVE_WIDTH, WAVE_HEIGHT, levels, colors.ink, 0.5).into_any_element()
        }
        VoicePillState::GettingLanguage { language, progress } => div()
            .flex()
            .items_center()
            .gap(px(7.0))
            .pr(px(8.0))
            .child(wave(NARROW_WIDTH, NARROW_HEIGHT, levels, colors.ink, 1.0))
            .child(ring(*progress, colors))
            .child(
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .text_size(px(12.0))
                    .line_height(px(16.0))
                    .child(format!("Getting {language} ready")),
            )
            .into_any_element(),
        VoicePillState::MicOff => div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .pl(px(8.0))
            .child(
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .text_meta()
                    .child(MICROPHONE_OFF),
            )
            .child(
                Button::new("voice-pill-settings", SETTINGS_LABEL)
                    .quiet()
                    .on_click(open_settings),
            )
            .into_any_element(),
        VoicePillState::DownloadFailed { language } => div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .pl(px(8.0))
            .child(
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .text_meta()
                    .child(format!("{language} didn't download. Check your internet.")),
            )
            .child(
                Button::new("voice-pill-try-again", "Try again")
                    .quiet()
                    .on_click(try_again),
            )
            .into_any_element(),
    };

    div()
        .flex()
        .items_center()
        .p(px(5.0))
        .max_w(px(max_width))
        .overflow_hidden()
        .rounded(px(CORNER_CONTAINER))
        .border_1()
        .border_color(colors.edge)
        .bg(colors.raise)
        .text_color(colors.ink)
        .shadow(vec![
            BoxShadow::new(px(0.0), px(2.0), colors.shade).blur_radius(px(8.0)),
        ])
        .child(body)
}

fn wave(width: f32, height: f32, levels: &[f32], color: Hsla, strength: f32) -> impl IntoElement {
    let levels = levels.to_vec();
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            paint_wave(bounds, &levels, color, strength, window);
        },
    )
    .flex_none()
    .w(px(width))
    .h(px(height))
}

fn paint_wave(
    bounds: gpui::Bounds<Pixels>,
    levels: &[f32],
    color: Hsla,
    strength: f32,
    window: &mut Window,
) {
    let width = bounds.size.width.as_f32();
    let height = bounds.size.height.as_f32();
    if width <= BAR_WIDTH || height <= 0.0 {
        return;
    }
    let count = 2 * (width as usize / 8) + 1;
    let step = width - BAR_WIDTH;
    for index in 0..count {
        let at = levels.len() as isize - count as isize + index as isize;
        let level = if at >= 0 {
            levels.get(at as usize).copied().unwrap_or(0.0)
        } else {
            0.0
        };
        let position = index as f32 / (count - 1).max(1) as f32;
        let lift = (level * 2.5).min(1.0).powf(0.75);
        let center = (1.0 - (2.0 * position - 1.0).abs()).max(0.0);
        let bar_height = 2.0 + (height - 3.0) * lift * (0.33 + 0.67 * center.sqrt());
        let fade = (position / 0.15).min((1.0 - position) / 0.15).min(1.0);
        let alpha = ((0.28 + 0.72 * lift) * fade * strength).clamp(0.0, 1.0);
        let x = bounds.left() + px(position * step);
        let y = bounds.top() + px((height - bar_height) * 0.5);
        let bar = gpui::Bounds::new(point(x, y), size(px(BAR_WIDTH), px(bar_height)));
        window.paint_quad(fill(bar, color.opacity(alpha)).corner_radii(px(BAR_WIDTH * 0.5)));
    }
}

pub(crate) fn ring(progress: f32, colors: ThemeColors) -> impl IntoElement {
    let progress = progress.clamp(0.0, 1.0);
    let track = colors.edge;
    let color = colors.main;
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let center = bounds.center();
            let radius = 6.0;
            let band = 2.0;
            if let Some(path) = arc_path(center, radius, 0.0, std::f32::consts::TAU, band) {
                window.paint_path(path, track);
            }
            let start = -std::f32::consts::FRAC_PI_2;
            let sweep = progress * std::f32::consts::TAU;
            if let Some(path) = arc_path(center, radius, start, sweep, band) {
                window.paint_path(path, color);
            }
        },
    )
    .flex_none()
    .size(px(15.0))
}
fn arc_path(center: Point<Pixels>, radius: f32, start: f32, sweep: f32, band: f32) -> Option<Path> {
    if sweep <= 0.0 || radius <= 0.0 {
        return None;
    }
    let at = |angle: f32| {
        point(
            center.x + px(radius * angle.cos()),
            center.y + px(radius * angle.sin()),
        )
    };
    let mut builder = PathBuilder::stroke(px(band));
    builder.move_to(at(start));
    let radii = point(px(radius), px(radius));
    if sweep > std::f32::consts::PI {
        builder.arc_to(radii, px(0.0), false, true, at(start + sweep * 0.5));
    }
    builder.arc_to(radii, px(0.0), false, true, at(start + sweep));
    if sweep >= std::f32::consts::TAU - 1e-4 {
        builder.close();
    }
    builder.build().ok()
}
