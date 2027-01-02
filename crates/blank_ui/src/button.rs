use std::time::{Duration, Instant};

use blank_theme::ActiveTheme;
use gpui::{
    App, ClickEvent, ElementId, FocusHandle, FontWeight, Global, Hsla, IntoElement, Keystroke,
    MouseButton, RenderOnce, SharedString, Window, div, prelude::*, px, rgb, svg,
};

use crate::TextStyles;
use crate::motion::Press;
use crate::sizes::{CONTROL_HEIGHT, CORNER_CONTROL};
use crate::{WorkingRing, WorkingRingSize};

/// Diameter of a round button.
const ROUND_SIZE: f32 = 26.0;

/// Height of a large button.
const LARGE_HEIGHT: f32 = 52.0;

/// Minimum width of a large button with a label and a fill or a line.
const LARGE_MIN_WIDTH: f32 = 232.0;

/// Corner of a large button.
const LARGE_CORNER: f32 = 8.0;

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// How soon a key that comes again is still held down: no finger is that quick.
const STILL_HELD: Duration = Duration::from_millis(200);

/// The key that presses a button, so that one press counts once however long it lasts. With
/// X11 a key held down can look as if it was let go and pressed again, over and over.
#[derive(Default)]
struct PressKey {
    seen: Option<Instant>,
    /// Whether it has pressed a button since it went down.
    spent: bool,
}

impl Global for PressKey {}

impl PressKey {
    fn see(&mut self, keystroke: &Keystroke, down: bool) {
        if !matches!(keystroke.key.as_str(), "enter" | "space") {
            return;
        }
        if down && self.seen.is_none_or(|seen| seen.elapsed() > STILL_HELD) {
            self.spent = false;
        }
        self.seen = Some(Instant::now());
    }

    /// Takes the press for a button. Returns whether it was still to be had.
    fn spend(&mut self) -> bool {
        !std::mem::replace(&mut self.spent, true)
    }
}

/// The green of a button that takes a call, and under the pointer.
const ANSWER: [u32; 2] = [0x1a8a4b, 0x157740];

/// The red of a button that ends a call, and under the pointer.
const END: [u32; 2] = [0xc2362a, 0xa92d22];

/// Visual style variant for [`Button`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonVariant {
    /// The one main action: soft blue fill with white text.
    #[default]
    Filled,
    /// A quiet text action, with no line and no fill.
    Text,
    /// A plain button with a thin line around it.
    Plain,
    /// A quiet text action, with no line and no fill.
    Quiet,
    /// A plain button for a problem or Delete, with red text.
    Danger,
    /// Green with white text, to take a call.
    Answer,
    /// Red with white text, to end a call.
    End,
}

/// A themed clickable button component.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: SharedString,
    variant: ButtonVariant,
    icon: Option<Vec<u8>>,
    icon_only: bool,
    working: bool,
    disabled: bool,
    large: bool,
    round: bool,
    low: Option<f32>,
    small: bool,
    full: bool,
    soft: bool,
    red: bool,
    on: bool,
    waiting: bool,
    focus: Option<FocusHandle>,
    on_click: Option<ClickHandler>,
}

impl Button {
    /// Creates a new button with an element ID and text label.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            variant: ButtonVariant::default(),
            icon: None,
            icon_only: false,
            working: false,
            disabled: false,
            large: false,
            round: false,
            low: None,
            small: false,
            full: false,
            soft: false,
            red: false,
            on: false,
            waiting: false,
            focus: None,
            on_click: None,
        }
    }

    /// Sets the visual variant.
    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Uses the quiet text action style.
    pub fn text(self) -> Self {
        self.variant(ButtonVariant::Text)
    }

    /// Uses the plain button style.
    pub fn plain(self) -> Self {
        self.variant(ButtonVariant::Plain)
    }

    /// Uses the quiet text action style.
    pub fn quiet(self) -> Self {
        self.variant(ButtonVariant::Quiet)
    }

    /// Uses the danger button style.
    pub fn danger(self) -> Self {
        self.variant(ButtonVariant::Danger)
    }

    /// Draws it in the softer color, for a button that stands beside more important ones.
    pub fn soft(mut self) -> Self {
        self.soft = true;
        self
    }

    /// Writes the words in red, for something that takes away.
    pub fn red(mut self) -> Self {
        self.red = true;
        self
    }

    /// Marks a plain button whose action is on, until it is pressed again.
    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }

    /// Writes the words bolder and in blue, for a plain button behind which somebody waits.
    pub fn waiting(mut self) -> Self {
        self.waiting = true;
        self
    }

    /// Places a 14 px icon, given as SVG bytes, before the label.
    pub fn icon(mut self, icon: impl Into<Vec<u8>>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Shows only a 16 px icon, given as SVG bytes, in a 28 px square with no label.
    pub fn icon_only(mut self, icon: impl Into<Vec<u8>>) -> Self {
        self.icon = Some(icon.into());
        self.icon_only = true;
        self
    }

    /// Shows a small turning ring in front of the word and makes the button not clickable.
    pub fn working(mut self, working: bool) -> Self {
        self.working = working;
        self
    }

    /// Disables pointer interaction and applies the disabled style.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Uses the large size: 52 px high, corner 8, label 17 semibold, in every variant.
    /// A large button with a fill or a line is at least 232 px wide.
    pub fn large(mut self) -> Self {
        self.large = true;
        self
    }

    /// Draws a round button 26 px across, for a round icon button.
    pub fn round(mut self) -> Self {
        self.round = true;
        self
    }

    /// Draws the button lower than usual: 24 px in a row of a table, 26 px in a page line.
    /// An icon button of 24 px is square; one of 26 px keeps its width.
    pub fn low(mut self, height: f32) -> Self {
        self.low = Some(height);
        self
    }

    /// Writes the label in small letters, for a button in a notice.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// Makes the button as wide as what it stands in.
    pub fn full(mut self) -> Self {
        self.full = true;
        self
    }

    /// Lets the keyboard reach the button, which shows it with a line. A press with the mouse
    /// leaves the keyboard where it was.
    pub fn by_keyboard(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone().tab_stop(true));
        self
    }

    /// Registers a click handler for the button.
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

/// The colors of a button with a fill of its own: at rest, its line, its text, under the
/// pointer and while pressed, each with its line.
fn filled_with([rest, over]: [u32; 2]) -> (Option<Hsla>, Hsla, Hsla, Hsla, Hsla, Hsla, Hsla) {
    let (rest, over) = (rgb(rest).into(), rgb(over).into());
    (Some(rest), rest, gpui::white(), over, over, over, over)
}

impl RenderOnce for Button {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors;
        let Button {
            id,
            label,
            variant,
            icon,
            icon_only,
            working,
            disabled,
            large,
            round,
            low,
            small,
            full,
            soft,
            red,
            on,
            waiting,
            focus,
            on_click,
        } = self;

        let height = if round {
            ROUND_SIZE
        } else if large {
            LARGE_HEIGHT
        } else {
            low.unwrap_or(CONTROL_HEIGHT)
        };
        let icon_width = if low.is_some_and(|height| height >= ROUND_SIZE) {
            CONTROL_HEIGHT
        } else {
            height
        };
        let corner = if round {
            ROUND_SIZE / 2.0
        } else if large {
            LARGE_CORNER
        } else {
            CORNER_CONTROL
        };
        let side_padding = match (large, low) {
            (true, _) => 20.0,
            (false, Some(_)) => 9.0,
            (false, None) => 12.0,
        };
        let inner_padding = if icon_only { 0.0 } else { side_padding - 1.0 };
        let wide =
            large && !icon_only && !matches!(variant, ButtonVariant::Text | ButtonVariant::Quiet);

        let (rest_bg, rest_border, text_color, hover_bg, hover_border, down_bg, down_border) =
            if disabled {
                match variant {
                    ButtonVariant::Filled | ButtonVariant::Answer | ButtonVariant::End => (
                        Some(colors.off_fill),
                        colors.off_fill,
                        if round { colors.off } else { colors.off_ink },
                        colors.off_fill,
                        colors.off_fill,
                        colors.off_fill,
                        colors.off_fill,
                    ),
                    ButtonVariant::Plain | ButtonVariant::Danger => (
                        None,
                        colors.off_line,
                        colors.off,
                        colors.off_line,
                        colors.off_line,
                        colors.off_line,
                        colors.off_line,
                    ),
                    ButtonVariant::Text | ButtonVariant::Quiet => (
                        None,
                        gpui::transparent_black(),
                        colors.off,
                        gpui::transparent_black(),
                        gpui::transparent_black(),
                        gpui::transparent_black(),
                        gpui::transparent_black(),
                    ),
                }
            } else {
                match variant {
                    ButtonVariant::Filled => (
                        Some(colors.main),
                        colors.main,
                        colors.on_main,
                        colors.over,
                        colors.over,
                        colors.down,
                        colors.down,
                    ),
                    ButtonVariant::Answer => filled_with(ANSWER),
                    ButtonVariant::End => filled_with(END),
                    ButtonVariant::Plain if on => (
                        Some(colors.pick),
                        colors.pick_line,
                        colors.ink,
                        colors.pick,
                        colors.pick_line,
                        colors.pick,
                        colors.pick_line,
                    ),
                    ButtonVariant::Plain => (
                        Some(colors.btn),
                        colors.edge,
                        colors.ink,
                        colors.btn_over,
                        colors.edge,
                        colors.btn_down,
                        colors.edge,
                    ),
                    ButtonVariant::Text | ButtonVariant::Quiet => (
                        None,
                        gpui::transparent_black(),
                        colors.ink,
                        colors.fill,
                        gpui::transparent_black(),
                        colors.btn_down,
                        gpui::transparent_black(),
                    ),
                    ButtonVariant::Danger => (
                        Some(colors.btn),
                        colors.edge,
                        colors.bad,
                        colors.bad_fill,
                        colors.bad_line,
                        colors.bad_down,
                        colors.bad_line,
                    ),
                }
            };

        let text_color = match (disabled, red, soft) {
            (false, true, _) => colors.bad,
            (false, false, true) => colors.soft,
            (false, ..) if waiting => colors.main,
            _ => text_color,
        };

        let press_id = ElementId::from((id.clone(), "button-press"));
        let mut button = div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(7.0))
            .h(px(height))
            .when(icon_only, |this| this.w(px(icon_width)).px(px(0.0)))
            .when(!icon_only, |this| this.px(px(side_padding)))
            .when(wide, |this| this.min_w(px(LARGE_MIN_WIDTH)))
            .when(full, |this| this.w_full())
            .rounded(px(corner))
            .border_1()
            .border_color(rest_border)
            .when_some(rest_bg, |this, bg| this.bg(bg))
            .when(large, |this| {
                this.text_size(px(17.0))
                    .line_height(px(22.0))
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .when(!large, |this| this.text_button())
            .when(small, |this| this.text_size(px(12.0)))
            .when(waiting, |this| this.font_weight(FontWeight::SEMIBOLD))
            .text_color(text_color)
            .whitespace_nowrap()
            .when(!disabled && !working, |this| {
                this.cursor_pointer()
                    .hover(move |style| style.bg(hover_bg).border_color(hover_border))
                    .active(move |style| style.bg(down_bg).border_color(down_border))
                    .when_some(on_click, |this, handler| {
                        this.on_click(move |event, window, cx| {
                            if !matches!(event, ClickEvent::Keyboard(_))
                                || cx.default_global::<PressKey>().spend()
                            {
                                handler(event, window, cx)
                            }
                        })
                    })
            })
            .when_some(focus, |this, focus| {
                this.track_focus(&focus)
                    .key_context("Button")
                    .on_key_down(|event, _, cx| {
                        cx.default_global::<PressKey>().see(&event.keystroke, true)
                    })
                    .on_key_up(|event, _, cx| {
                        cx.default_global::<PressKey>().see(&event.keystroke, false)
                    })
                    .focus_visible(move |style| {
                        style
                            .border_2()
                            .border_color(colors.focus)
                            .px(px(inner_padding))
                    })
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            });

        if working {
            button = button.child(WorkingRing::new(WorkingRingSize::Small));
        } else if let Some(icon) = icon {
            button = button.child(
                svg()
                    .data(&icon)
                    .flex_none()
                    .size(px(if icon_only { 16.0 } else { 14.0 }))
                    .text_color(text_color),
            );
        }

        if !icon_only {
            button = button.child(label);
        }

        Press::new(press_id, button).into_any_element()
    }
}
