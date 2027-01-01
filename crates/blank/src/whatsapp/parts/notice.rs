//! The yellow notice: what Meta limits or stops, and the one button that solves it.

use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles, WorkingRing, WorkingRingSize, icons, sizes::CORNER_CONTROL};
use gpui::{
    App, FontWeight, HighlightStyle, IntoElement, RenderOnce, SharedString, StyledText, Window,
    div, prelude::*, px, svg,
};

/// What stands in front of the words of a [`Notice`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NoticeSign {
    /// Something is wrong or not allowed.
    #[default]
    Alert,
    /// Something passes with time.
    Clock,
    /// Somebody is blocked.
    Ban,
    /// Blank is busy with it. The notice is grey instead of yellow.
    Working,
}

/// A yellow box with a sign, words and at most one button. It fills the width it is given;
/// the room around it belongs to the place it stands in.
#[derive(IntoElement)]
pub struct Notice {
    words: SharedString,
    strong: Option<SharedString>,
    sign: NoticeSign,
    icon: Option<&'static [u8]>,
    calm: bool,
    narrow: bool,
    small: bool,
    button: Option<Button>,
}

impl Notice {
    pub fn new(words: impl Into<SharedString>) -> Self {
        Self {
            words: words.into(),
            strong: None,
            sign: NoticeSign::Alert,
            icon: None,
            calm: false,
            narrow: false,
            small: false,
            button: None,
        }
    }

    /// Chooses the sign. It is the exclamation mark by default.
    pub fn sign(mut self, sign: NoticeSign) -> Self {
        self.sign = sign;
        self
    }

    /// Shows `icon`, given as SVG bytes, instead of one of the signs.
    pub fn icon(mut self, icon: &'static [u8]) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Makes the first place where `part` stands in the words a little bolder, such as a count.
    pub fn strong(mut self, part: impl Into<SharedString>) -> Self {
        self.strong = Some(part.into());
        self
    }

    /// Draws the notice grey, for something that is simply so.
    pub fn calm(mut self) -> Self {
        self.calm = true;
        self
    }

    /// Keeps the sign beside the first line, for a side panel where the words take several.
    pub fn narrow(mut self) -> Self {
        self.narrow = true;
        self
    }

    /// Writes it in the small letters that notices have in the box for writing.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// The one button it may have, at the right.
    pub fn button(mut self, button: Button) -> Self {
        self.button = Some(button.plain());
        self
    }
}

impl RenderOnce for Notice {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors;
        let working = self.sign == NoticeSign::Working && self.icon.is_none();
        let (fill, line, ink) = if self.calm || working {
            (colors.band, colors.line, colors.soft)
        } else {
            (colors.note_fill, colors.note_line, colors.note_ink)
        };
        let sign = if working {
            div()
                .flex_none()
                .text_color(ink)
                .child(WorkingRing::new(WorkingRingSize::Small))
                .into_any_element()
        } else {
            let icon = self.icon.unwrap_or(match self.sign {
                NoticeSign::Alert | NoticeSign::Working => icons::CIRCLE_ALERT,
                NoticeSign::Clock => icons::CLOCK,
                NoticeSign::Ban => icons::BAN,
            });
            svg()
                .data(icon)
                .flex_none()
                .size(px(15.0))
                .when(self.narrow, |this| this.mt(px(2.0)))
                .text_color(ink)
                .into_any_element()
        };
        let strong = self.strong.and_then(|part| {
            let start = self.words.find(part.as_ref())?;
            Some(start..start + part.len())
        });
        let words = StyledText::new(self.words).with_highlights(strong.map(|range| {
            let style = HighlightStyle {
                font_weight: Some(FontWeight(550.0)),
                ..Default::default()
            };
            (range, style)
        }));
        div()
            .flex()
            .w_full()
            .when(self.narrow, |this| this.items_start())
            .when(!self.narrow, |this| this.items_center())
            .gap(px(8.0))
            .px(px(10.0))
            .py(px(7.0))
            .rounded(px(CORNER_CONTROL))
            .border_1()
            .border_color(line)
            .bg(fill)
            .text_body()
            .when(self.small, |this| {
                this.text_size(px(12.0)).line_height(px(18.0))
            })
            .text_color(colors.ink)
            .child(sign)
            .child(div().flex_1().min_w_0().child(words))
            .when_some(self.button, |this, button| {
                this.child(
                    div()
                        .flex_none()
                        .my(px(-2.0))
                        .mr(px(-3.0))
                        .ml(px(4.0))
                        .child(button),
                )
            })
    }
}
