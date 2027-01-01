//! The frame of one message: its bubble, the line under it with the time and the ticks, what
//! went wrong and a reaction.

use blank_theme::ActiveTheme;
use blank_ui::{icons, sizes::CORNER_CONTAINER};
use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, Hsla, IntoElement, ParentElement,
    RenderOnce, SharedString, Window, div, prelude::*, px, relative, svg,
};

/// How wide a bubble gets at most, as a share of the chat.
const WIDEST: f32 = 0.76;

type Press = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// How far a message of ours has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    /// WhatsApp has it. One tick.
    Sent,
    /// It is on their phone. Two ticks.
    Delivered,
    /// They read it. Two blue ticks.
    Read,
}

/// Why a message didn't arrive, in red, with the button that tries again when there is one.
struct Wrong {
    words: SharedString,
    button: Option<(SharedString, Press)>,
}

/// One message in the chat: at the left from a customer, at the right from the business.
#[derive(IntoElement)]
pub struct Bubble {
    id: ElementId,
    mine: bool,
    bare: bool,
    time: SharedString,
    tick: Option<Tick>,
    on_ticks: Option<Press>,
    wrong: Option<Wrong>,
    later: Option<SharedString>,
    reaction: Option<SharedString>,
    children: Vec<AnyElement>,
}

impl Bubble {
    /// A bubble with `time` under it, such as `10:42 am` or `Nina, 10:50 am`.
    pub fn new(id: impl Into<ElementId>, mine: bool, time: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            mine,
            bare: false,
            time: time.into(),
            tick: None,
            on_ticks: None,
            wrong: None,
            later: None,
            reaction: None,
            children: Vec::new(),
        }
    }

    /// Draws no bubble around it, for a sticker.
    pub fn bare(mut self, bare: bool) -> Self {
        self.bare = bare;
        self
    }

    /// How far it has come.
    pub fn tick(mut self, tick: Option<Tick>) -> Self {
        self.tick = tick;
        self
    }

    /// What a press on the time and the ticks does.
    pub fn on_ticks(
        mut self,
        press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_ticks = Some(Box::new(press));
        self
    }

    /// Says in red why it didn't arrive.
    pub fn wrong(mut self, words: impl Into<SharedString>) -> Self {
        self.wrong = Some(Wrong {
            words: words.into(),
            button: None,
        });
        self
    }

    /// The button behind the words of [`wrong`](Self::wrong).
    pub fn wrong_button(
        mut self,
        label: impl Into<SharedString>,
        press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        if let Some(wrong) = self.wrong.as_mut() {
            wrong.button = Some((label.into(), Box::new(press)));
        }
        self
    }

    /// A line under what went wrong: when it can be sent again.
    pub fn later(mut self, words: impl Into<SharedString>) -> Self {
        self.later = Some(words.into());
        self
    }

    /// The reaction on it.
    pub fn reaction(mut self, emoji: Option<SharedString>) -> Self {
        self.reaction = emoji;
        self
    }
}

impl ParentElement for Bubble {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

/// A line of small words under a message, at its right.
fn small_line(color: Hsla) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(5.0))
        .mt(px(2.0))
        .text_size(px(11.0))
        .line_height(px(14.0))
        .text_color(color)
}

impl RenderOnce for Bubble {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors;
        let mine = self.mine;
        let (fill, line) = if self.bare {
            (gpui::transparent_black(), gpui::transparent_black())
        } else if mine {
            (colors.fill, colors.fill)
        } else {
            (colors.tile, colors.line)
        };

        let time = small_line(colors.soft)
            .id("time")
            .child(self.time)
            .when_some(self.tick, |this, tick| {
                let (icon, color) = match tick {
                    Tick::Sent => (icons::CHECK, colors.soft),
                    Tick::Delivered => (icons::CHECK_CHECK, colors.soft),
                    Tick::Read => (icons::CHECK_CHECK, colors.wait),
                };
                this.child(svg().data(icon).size(px(13.0)).text_color(color))
            })
            .when_some(self.on_ticks, |this, press| {
                this.cursor_pointer().on_click(press)
            });

        let wrong = self.wrong.map(|wrong| {
            small_line(colors.bad)
                .child(
                    svg()
                        .data(icons::CIRCLE_ALERT)
                        .flex_none()
                        .size(px(13.0))
                        .text_color(colors.bad),
                )
                .child(div().min_w_0().child(wrong.words))
                .when_some(wrong.button, |this, (label, press)| {
                    this.child(
                        div()
                            .id("again")
                            .flex_none()
                            .ml(px(5.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.wait)
                            .cursor_pointer()
                            .on_click(press)
                            .child(label),
                    )
                })
        });

        let reaction = self.reaction.map(|emoji| {
            div()
                .absolute()
                .right(px(8.0))
                .bottom(px(-12.0))
                .h(px(20.0))
                .px(px(6.0))
                .rounded(px(10.0))
                .border_1()
                .border_color(colors.line)
                .bg(colors.bg)
                .text_size(px(12.0))
                .line_height(px(18.0))
                .child(emoji)
        });

        div()
            .flex()
            .w_full()
            .when(mine, |this| this.justify_end())
            .child(
                div()
                    .id(self.id)
                    .relative()
                    .flex()
                    .flex_col()
                    .max_w(relative(WIDEST))
                    .min_w_0()
                    .pt(px(7.0))
                    .pb(px(6.0))
                    .pr(px(11.0))
                    .pl(px(if self.bare { 0.0 } else { 11.0 }))
                    .border_1()
                    .border_color(line)
                    .rounded(px(CORNER_CONTAINER))
                    .bg(fill)
                    .when(reaction.is_some(), |this| this.mb(px(10.0)))
                    .text_size(px(13.0))
                    .line_height(px(20.0))
                    .text_color(colors.ink)
                    .children(self.children)
                    .child(time)
                    .children(wrong)
                    .children(self.later.map(|words| small_line(colors.soft).child(words)))
                    .children(reaction),
            )
    }
}
