//! What stands in a menu.

use blank_theme::ActiveTheme;
use blank_ui::{TextStyles, sizes::CORNER_SMALL};
use gpui::{App, Div, FontWeight, SharedString, div, prelude::*, px, svg};

/// One line of a menu.
#[derive(Clone, Debug)]
pub enum MenuLine {
    /// Quiet words above the choices that follow.
    Heading(SharedString),
    /// A thin line.
    Separator,
    /// Something to take.
    Choice(MenuChoice),
}

/// Something to take from a menu. Its key is handed back.
#[derive(Clone, Debug)]
pub struct MenuChoice {
    pub key: SharedString,
    pub words: SharedString,
    more: Option<SharedString>,
    icon: Option<&'static [u8]>,
    chosen: bool,
    dangerous: bool,
    /// Shown, but not to be taken.
    pub disabled: bool,
}

impl MenuChoice {
    pub fn new(key: impl Into<SharedString>, words: impl Into<SharedString>) -> Self {
        Self {
            key: key.into(),
            words: words.into(),
            more: None,
            icon: None,
            chosen: false,
            dangerous: false,
            disabled: false,
        }
    }

    /// Quiet words at the right, such as why it can't be taken.
    pub fn more(mut self, words: impl Into<SharedString>) -> Self {
        self.more = Some(words.into());
        self
    }

    /// An icon in front, as SVG bytes.
    pub fn icon(mut self, icon: &'static [u8]) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Marks the choice that holds now.
    pub fn chosen(mut self, chosen: bool) -> Self {
        self.chosen = chosen;
        self
    }

    /// Shows the choice in red, for what can't be taken back.
    pub fn dangerous(mut self) -> Self {
        self.dangerous = true;
        self
    }

    /// Shows the choice without letting it be taken.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl From<MenuChoice> for MenuLine {
    fn from(choice: MenuChoice) -> Self {
        Self::Choice(choice)
    }
}

impl MenuLine {
    /// The choice on this line, when it holds one.
    pub fn choice(&self) -> Option<&MenuChoice> {
        match self {
            Self::Choice(choice) => Some(choice),
            Self::Heading(_) | Self::Separator => None,
        }
    }

    /// The line as it looks, marked while `lit` is the one the keys are on.
    pub fn draw(&self, lit: bool, cx: &App) -> Div {
        let colors = cx.theme().colors;
        match self {
            Self::Heading(words) => div()
                .px(px(9.0))
                .pt(px(7.0))
                .pb(px(4.0))
                .text_meta()
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.soft)
                .child(words.clone()),
            Self::Separator => div().my(px(4.0)).h(px(1.0)).bg(colors.line),
            Self::Choice(choice) => choice.draw(lit, cx),
        }
    }
}

impl MenuChoice {
    fn draw(&self, lit: bool, cx: &App) -> Div {
        let colors = cx.theme().colors;
        let (ink, quiet) = match (self.disabled, self.dangerous) {
            (true, _) => (colors.off, colors.off),
            (false, true) => (colors.bad, colors.soft),
            (false, false) => (colors.ink, colors.soft),
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(9.0))
            .h(px(27.0))
            .px(px(9.0))
            .rounded(px(CORNER_SMALL))
            .whitespace_nowrap()
            .text_color(ink)
            .when(lit, |this| this.bg(colors.hover))
            .when(self.chosen, |this| this.bg(colors.pick))
            .when(!self.chosen && !self.disabled, |this| {
                this.hover(move |style| style.bg(colors.hover))
            })
            .children(
                self.icon
                    .map(|icon| svg().data(icon).flex_none().size(px(16.0)).text_color(ink)),
            )
            .child(div().flex_1().child(self.words.clone()))
            .children(
                self.more
                    .clone()
                    .map(|more| div().ml(px(13.0)).text_color(quiet).child(more)),
            )
    }
}
