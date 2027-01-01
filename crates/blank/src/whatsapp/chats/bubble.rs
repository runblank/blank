//! The frame of one message: its bubble, the line under it with the time and the ticks, what
//! went wrong, a reaction, and the tools that show while the pointer is over it.

use blank_theme::ActiveTheme;
use blank_ui::{icons, sizes::CORNER_CONTAINER};
use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, Hsla, IntoElement, ParentElement,
    RenderOnce, SharedString, Window, div, prelude::*, px, relative, svg,
};

use crate::whatsapp::parts::popup_under;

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
    beside_time: Option<AnyElement>,
    under_time: Option<AnyElement>,
    under_react: Option<AnyElement>,
    under_pin: Option<AnyElement>,
    on_react: Option<Press>,
    on_reply: Option<Press>,
    on_pin: Option<Press>,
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
            beside_time: None,
            under_time: None,
            under_react: None,
            under_pin: None,
            on_react: None,
            on_reply: None,
            on_pin: None,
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

    /// What stands at the left of the line with the time. The line is a little larger then.
    pub fn beside_time(mut self, piece: Option<AnyElement>) -> Self {
        self.beside_time = piece;
        self
    }

    /// What floats under the time and the ticks.
    pub fn under_time(mut self, popup: Option<AnyElement>) -> Self {
        self.under_time = popup;
        self
    }

    /// What floats under the tool that reacts. It keeps the tools in sight.
    pub fn under_react(mut self, popup: Option<AnyElement>) -> Self {
        self.under_react = popup;
        self
    }

    /// What floats under the tool that pins. It keeps the tools in sight.
    pub fn under_pin(mut self, popup: Option<AnyElement>) -> Self {
        self.under_pin = popup;
        self
    }

    /// The tool that reacts to it.
    pub fn on_react(
        mut self,
        press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_react = Some(Box::new(press));
        self
    }

    /// The tool that answers it.
    pub fn on_reply(
        mut self,
        press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_reply = Some(Box::new(press));
        self
    }

    /// The tool that pins it over the chat.
    pub fn on_pin(mut self, press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_pin = Some(Box::new(press));
        self
    }
}

impl ParentElement for Bubble {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

/// How high the line with the time is.
const TIME_HEIGHT: f32 = 14.0;
/// How large a tool beside a bubble is.
const TOOL_SIZE: f32 = 26.0;

/// A line of small words under a message, at its right.
fn small_line(color: Hsla) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(5.0))
        .mt(px(2.0))
        .text_size(px(11.0))
        .line_height(px(TIME_HEIGHT))
        .text_color(color)
}

/// A tool beside a bubble: an icon in a square that fills under the pointer.
fn tool(id: &'static str, icon: &'static [u8], held: bool, press: Press, cx: &App) -> AnyElement {
    let colors = cx.theme().colors;
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(TOOL_SIZE))
        .rounded(px(5.0))
        .group("tool")
        .when(held, |this| this.bg(colors.fill))
        .hover(|style| style.bg(colors.fill))
        .cursor_pointer()
        .on_click(press)
        .child(
            svg()
                .data(icon)
                .size(px(15.0))
                .text_color(if held { colors.ink } else { colors.soft })
                .group_hover("tool", |style| style.text_color(colors.ink)),
        )
        .into_any_element()
}

impl RenderOnce for Bubble {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors;
        let group = SharedString::from(format!("bubble-{:?}", self.id));
        let (mine, pinning) = (self.mine, self.under_pin.is_some());
        let held = self.under_react.is_some() || pinning;
        let (fill, line) = if self.bare {
            (gpui::transparent_black(), gpui::transparent_black())
        } else if mine {
            (colors.fill, colors.fill)
        } else {
            (colors.tile, colors.line)
        };

        let has_time = !self.time.is_empty();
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
            })
            .relative()
            .children(self.under_time.map(|popup| popup_under(TIME_HEIGHT, popup)));
        let time = match self.beside_time {
            Some(piece) => small_line(colors.soft)
                .justify_between()
                .gap(px(24.0))
                .child(piece)
                .child(time.flex_none().mt_0().text_size(px(12.0)))
                .into_any_element(),
            None => time.into_any_element(),
        };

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

        let has_tools = self.on_react.is_some() || self.on_reply.is_some() || self.on_pin.is_some();
        let tools = has_tools.then(|| {
            div()
                .absolute()
                .top_0()
                .flex()
                .gap(px(2.0))
                .map(|this| {
                    if mine {
                        this.right(relative(1.0)).pr(px(6.0))
                    } else {
                        this.left(relative(1.0)).pl(px(6.0))
                    }
                })
                .when(!held, |this| {
                    this.opacity(0.0)
                        .group_hover(group.clone(), |style| style.opacity(1.0))
                        .hover(|style| style.opacity(1.0))
                })
                .when_some(self.on_react, |this, press| {
                    let popup = self.under_react.map(|popup| popup_under(TOOL_SIZE, popup));
                    this.child(
                        div()
                            .relative()
                            .child(tool("react", icons::SMILE, held, press, cx))
                            .children(popup),
                    )
                })
                .when_some(self.on_reply, |this, press| {
                    this.child(tool("reply", icons::REPLY, false, press, cx))
                })
                .when_some(self.on_pin, |this, press| {
                    let popup = self.under_pin.map(|popup| popup_under(TOOL_SIZE, popup));
                    this.child(
                        div()
                            .relative()
                            .child(tool("pin", icons::PIN, pinning, press, cx))
                            .children(popup),
                    )
                })
        });

        // It is no child of the bubble, whose border would be painted over it.
        let reaction = self.reaction.map(|emoji| {
            div()
                .absolute()
                .right(px(9.0))
                .bottom(px(-11.0))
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

        let bubble = div()
            .id(self.id)
            .group(group)
            .relative()
            .flex()
            .flex_col()
            .min_w_0()
            .pt(px(7.0))
            .pb(px(6.0))
            .pr(px(11.0))
            .pl(px(if self.bare { 0.0 } else { 11.0 }))
            .border_1()
            .border_color(line)
            .rounded(px(CORNER_CONTAINER))
            .bg(fill)
            .text_size(px(13.0))
            .line_height(px(20.0))
            .text_color(colors.ink)
            .children(self.children)
            .children(has_time.then_some(time))
            .children(wrong)
            .children(self.later.map(|words| small_line(colors.soft).child(words)))
            .children(tools);
        div()
            .flex()
            .w_full()
            .when(mine, |this| this.justify_end())
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .max_w(relative(WIDEST))
                    .min_w_0()
                    .when(reaction.is_some(), |this| this.mb(px(10.0)))
                    .child(bubble)
                    .children(reaction),
            )
    }
}
