use blank_theme::ActiveTheme;
use gpui::{
    App, ClickEvent, ElementId, IntoElement, RenderOnce, SharedString, Window, div, prelude::*, px,
};

use crate::TextStyles;
use crate::motion::Count;

/// A figure written ready to read, read back as a number that can count to a new
/// figure in the same form.
struct FigureText {
    value: f64,
    prefix: String,
    suffix: String,
    decimals: u8,
    grouped: bool,
    original: SharedString,
}

impl FigureText {
    /// Reads a figure with an optional prefix and suffix around a plain number.
    fn parse(text: &str) -> Option<Self> {
        let first = text
            .char_indices()
            .find(|(_, ch)| ch.is_ascii_digit())
            .map(|(index, _)| index)?;
        let last = text
            .char_indices()
            .rev()
            .find(|(_, ch)| ch.is_ascii_digit())
            .map(|(index, ch)| index + ch.len_utf8())?;
        let core = &text[first..last];
        if !core
            .chars()
            .all(|ch| ch.is_ascii_digit() || ch == ',' || ch == '.')
            || core.matches('.').count() > 1
        {
            return None;
        }
        let plain: String = core.chars().filter(|ch| *ch != ',').collect();
        let value: f64 = plain.parse().ok()?;
        if !value.is_finite() {
            return None;
        }
        let prefix = text[..first].to_string();
        let value = if prefix.trim_end().ends_with('-') {
            -value
        } else {
            value
        };
        let decimals = plain
            .split_once('.')
            .map(|(_, fraction)| fraction.len().min(4) as u8)
            .unwrap_or(0);
        Some(Self {
            value,
            prefix,
            suffix: text[last..].to_string(),
            decimals,
            grouped: core.contains(','),
            original: text.to_owned().into(),
        })
    }

    /// Writes the figure at `value` in the same form as the original.
    fn write(&self, value: f64) -> String {
        if value == self.value {
            return self.original.to_string();
        }
        if !value.is_finite() {
            return String::new();
        }
        let magnitude = value.abs();
        let mut number = format!("{:.*}", self.decimals as usize, magnitude);
        if self.grouped {
            let (whole, fraction) = match number.find('.') {
                Some(index) => (number[..index].to_string(), number[index..].to_string()),
                None => (number.clone(), String::new()),
            };
            let mut grouped = String::with_capacity(whole.len() + whole.len() / 3);
            for (index, ch) in whole.chars().enumerate() {
                if index > 0 && (whole.len() - index) % 3 == 0 {
                    grouped.push(',');
                }
                grouped.push(ch);
            }
            number = grouped + &fraction;
        }
        let negative = value < 0.0 && magnitude > 0.0 && !self.prefix.trim_end().ends_with('-');
        let sign = if negative { "-" } else { "" };
        format!("{sign}{}{}{}", self.prefix, number, self.suffix)
    }
}

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// The tone of a [`NumberTile`]'s quiet note.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TileTone {
    /// Neutral quiet text.
    #[default]
    Plain,
    /// A note about something good.
    Good,
    /// A note about something that needs a look.
    Bad,
    /// A note about something waiting for a yes.
    Wait,
}

/// One figure with a label, and optionally a quiet note under it.
#[derive(IntoElement)]
pub struct NumberTile {
    id: ElementId,
    label: SharedString,
    value: SharedString,
    note: Option<SharedString>,
    tone: TileTone,
    on_click: Option<ClickHandler>,
}

impl NumberTile {
    /// Creates a tile with a label and a figure written ready to read.
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        value: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            value: value.into(),
            note: None,
            tone: TileTone::Plain,
            on_click: None,
        }
    }

    /// Adds a quiet note under the figure.
    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.note = Some(note.into());
        self
    }

    /// Sets the tone that colours the note.
    pub fn tone(mut self, tone: TileTone) -> Self {
        self.tone = tone;
        self
    }

    /// Makes the tile a tab stop that can be clicked with the pointer, Enter or Space.
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for NumberTile {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors;
        let NumberTile {
            id,
            label,
            value,
            note,
            tone,
            on_click,
        } = self;
        let note_color = match tone {
            TileTone::Plain | TileTone::Good => colors.soft,
            TileTone::Bad => colors.bad,
            TileTone::Wait => colors.wait,
        };

        let shown_value: gpui::AnyElement = match FigureText::parse(&value) {
            Some(figure) => Count::new(
                ElementId::from((id.clone(), "number-count")),
                figure.value,
                move |shown| figure.write(shown),
            )
            .into_any_element(),
            None => div().child(value.clone()).into_any_element(),
        };
        let tile = div()
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_meta()
                    .line_height(px(17.0))
                    .text_color(colors.soft)
                    .child(label),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_figure()
                    .text_color(colors.ink)
                    .child(shown_value),
            )
            .when_some(note, |this, note| {
                this.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_meta()
                        .line_height(px(17.0))
                        .text_color(note_color)
                        .child(note),
                )
            });

        if let Some(handler) = on_click {
            tile.id(id)
                .focusable()
                .tab_stop(true)
                .cursor_pointer()
                .rounded(px(6.0))
                .hover(move |style| style.bg(colors.hover))
                .focus(move |style| style.bg(colors.pick))
                .on_click(move |event, window, cx| handler(event, window, cx))
                .into_any_element()
        } else {
            tile.into_any_element()
        }
    }
}
