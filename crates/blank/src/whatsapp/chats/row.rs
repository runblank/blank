//! One chat in the list at the left.

use std::ops::Range;

use blank_theme::ActiveTheme;
use blank_ui::{icons, sizes::CORNER_CONTROL};
use gpui::{
    App, ClickEvent, ElementId, FontWeight, HighlightStyle, IntoElement, RenderOnce, SharedString,
    StyledText, Window, div, prelude::*, px, svg,
};

/// How high a row is. Every row has the same height, so a long list knows where each stands.
pub const ROW_HEIGHT: f32 = 58.0;

type Press = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// The line under the name: what was said or done last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LastLine {
    /// What the customer wrote.
    Theirs(SharedString),
    /// What the business sent, after a tick.
    Ours(SharedString),
    /// Something else with an icon of its own, such as a call.
    Other(&'static [u8], SharedString),
    /// Something that went wrong, in red after an icon.
    Wrong(&'static [u8], SharedString),
}

/// One chat in the list: who, when, what was last said and on which number.
#[derive(IntoElement)]
pub struct ChatRow {
    id: ElementId,
    name: SharedString,
    marks: Vec<Range<usize>>,
    time: SharedString,
    last: LastLine,
    last_marks: Vec<Range<usize>>,
    number: SharedString,
    group: bool,
    waiting: bool,
    open: bool,
    on_click: Option<Press>,
}

impl ChatRow {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, last: LastLine) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            marks: Vec::new(),
            time: SharedString::default(),
            last,
            last_marks: Vec::new(),
            number: SharedString::default(),
            group: false,
            waiting: false,
            open: false,
            on_click: None,
        }
    }

    /// When something was last said, at the right of the name.
    pub fn time(mut self, time: impl Into<SharedString>) -> Self {
        self.time = time.into();
        self
    }

    /// The number the chat is on, or another short word at the right of the last line.
    pub fn number(mut self, number: impl Into<SharedString>) -> Self {
        self.number = number.into();
        self
    }

    /// Marks what was searched for, in the name and in the last line.
    pub fn marks(mut self, name: Vec<Range<usize>>, last: Vec<Range<usize>>) -> Self {
        self.marks = name;
        self.last_marks = last;
        self
    }

    /// It is a group.
    pub fn group(mut self, group: bool) -> Self {
        self.group = group;
        self
    }

    /// Nobody has answered yet.
    pub fn waiting(mut self, waiting: bool) -> Self {
        self.waiting = waiting;
        self
    }

    /// It is the chat at the right.
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    pub fn on_click(
        mut self,
        press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(press));
        self
    }
}

impl RenderOnce for ChatRow {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors;
        let waiting = self.waiting;
        let marked = HighlightStyle {
            background_color: Some(colors.pick),
            ..Default::default()
        };
        let words = |text: SharedString, marks: Vec<Range<usize>>| {
            StyledText::new(text).with_highlights(marks.into_iter().map(|range| (range, marked)))
        };
        let (icon, last, ink) = match self.last {
            LastLine::Theirs(words) => (None, words, None),
            LastLine::Ours(words) => (Some(icons::CHECK), words, None),
            LastLine::Other(icon, words) => (Some(icon), words, None),
            LastLine::Wrong(icon, words) => (Some(icon), words, Some(colors.bad)),
        };
        let ink = ink.unwrap_or(if waiting { colors.ink } else { colors.soft });
        let side = || {
            div()
                .flex_none()
                .text_size(px(12.0))
                .text_color(colors.soft)
        };
        let line = || div().flex().gap(px(10.0)).h(px(20.0)).w_full();
        div()
            .id(self.id)
            .relative()
            .flex()
            .flex_col()
            .h(px(ROW_HEIGHT))
            .w_full()
            .pt(px(9.0))
            .pl(px(22.0))
            .pr(px(10.0))
            .text_size(px(13.0))
            .line_height(px(20.0))
            .map(|this| {
                if self.open {
                    this.bg(colors.pick).rounded(px(CORNER_CONTROL))
                } else {
                    this.border_b_1().border_color(colors.line)
                }
            })
            .cursor_pointer()
            .when_some(self.on_click, |this, press| this.on_click(press))
            .when(waiting, |this| {
                this.child(
                    div()
                        .absolute()
                        .left(px(8.0))
                        .top(px(15.0))
                        .size(px(7.0))
                        .rounded(px(2.0))
                        .bg(colors.main),
                )
            })
            .child(
                line()
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .items_center()
                            .gap(px(5.0))
                            .min_w_0()
                            .font_weight(FontWeight(if waiting { 650.0 } else { 500.0 }))
                            .text_color(colors.ink)
                            .when(self.group, |this| {
                                this.child(
                                    svg()
                                        .data(icons::USERS)
                                        .flex_none()
                                        .size(px(13.0))
                                        .text_color(colors.soft),
                                )
                            })
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .child(words(self.name, self.marks)),
                            ),
                    )
                    .child(side().child(self.time)),
            )
            .child(
                line()
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .items_center()
                            .gap(px(if ink == colors.bad { 5.0 } else { 4.0 }))
                            .min_w_0()
                            .text_color(ink)
                            .when_some(icon, |this, icon| {
                                this.child(
                                    svg().data(icon).flex_none().size(px(13.0)).text_color(ink),
                                )
                            })
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .child(words(last, self.last_marks)),
                            ),
                    )
                    .child(side().child(self.number)),
            )
    }
}
