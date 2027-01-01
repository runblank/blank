//! How a template, campaign, flow or product stands: a small square and a word.

use blank_theme::ActiveTheme;
use blank_ui::{TextStyles, sizes::CORNER_MARK};
use gpui::{App, IntoElement, RenderOnce, SharedString, Window, div, prelude::*, px};

/// The look of the small square.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StateTone {
    /// Nothing happens with it, such as a draft or something archived. Grey.
    #[default]
    Still,
    /// Waits for Meta or for its time. An empty square.
    Waits,
    /// Under way. Dark.
    Underway,
    /// Needs attention. Amber.
    Attention,
    /// Good. Green.
    Good,
    /// Bad. Red.
    Bad,
}

/// A small square and a word, for a row of a table and the top of a side panel.
#[derive(IntoElement)]
pub struct StateMark {
    tone: StateTone,
    word: SharedString,
}

impl StateMark {
    pub fn new(tone: StateTone, word: impl Into<SharedString>) -> Self {
        Self {
            tone,
            word: word.into(),
        }
    }
}

impl RenderOnce for StateMark {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors;
        let square = div().flex_none().size(px(7.0)).rounded(px(CORNER_MARK));
        let square = match self.tone {
            StateTone::Still => square.bg(colors.status_new),
            StateTone::Waits => square.border(px(1.5)).border_color(colors.mark),
            StateTone::Underway => square.bg(colors.status_talk),
            StateTone::Attention => square.bg(colors.status_sent),
            StateTone::Good => square.bg(colors.status_ok),
            StateTone::Bad => square.bg(colors.status_late),
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(7.0))
            .text_body()
            .text_color(colors.ink)
            .whitespace_nowrap()
            .child(square)
            .child(self.word)
    }
}
