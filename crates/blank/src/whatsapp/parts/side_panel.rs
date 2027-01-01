//! What stands at the right of a list about the marked row.

use std::rc::Rc;

use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles, icons, sizes::CORNER_CONTROL};
use gpui::{
    AnyElement, App, Div, IntoElement, RenderOnce, SharedString, Window, div, prelude::*, px,
};

use super::{dialog::Close, notice::Notice, state_mark::StateMark};

/// How wide a side panel is.
pub const SIDE_PANEL_WIDTH: f32 = 334.0;

/// The panel at the right of a list: a name with a cross, how it stands, its buttons, and
/// whatever more is added as children. Keep 20 px free at both sides of a child.
#[derive(IntoElement)]
pub struct SidePanel {
    title: SharedString,
    close: Close,
    mark: Option<StateMark>,
    more: Vec<SharedString>,
    about: Option<SharedString>,
    known: Vec<AnyElement>,
    first: Option<Button>,
    actions: Vec<AnyElement>,
    children: Vec<AnyElement>,
}

impl SidePanel {
    pub fn new(
        title: impl Into<SharedString>,
        close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            title: title.into(),
            close: Rc::new(close),
            mark: None,
            more: Vec::new(),
            about: None,
            known: Vec::new(),
            first: None,
            actions: Vec::new(),
            children: Vec::new(),
        }
    }

    /// How it stands, under the name.
    pub fn mark(mut self, mark: StateMark) -> Self {
        self.mark = Some(mark);
        self
    }

    /// Small quiet words beside how it stands, or under the name. More of them stand one after
    /// the other.
    pub fn more(mut self, words: impl Into<SharedString>) -> Self {
        self.more.push(words.into());
        self
    }

    /// What it is for, in a person's own words, in as many lines as they need.
    pub fn about(mut self, words: impl Into<SharedString>) -> Self {
        self.about = Some(words.into());
        self
    }

    /// Puts a notice over the buttons.
    pub fn notice(mut self, notice: Notice) -> Self {
        let notice = div().child(notice.narrow());
        let notice = notice.flex_none().mt(px(10.0)).mx(px(20.0));
        self.known.push(notice.into_any_element());
        self
    }

    /// Says over the buttons why Meta said no, in a red box.
    pub fn reason(mut self, words: impl Into<SharedString>, cx: &App) -> Self {
        self.known.push(reason_box(words, cx).into_any_element());
        self
    }

    /// The button that puts right what a notice says, as wide as the panel over the others.
    pub fn first_action(mut self, button: Button) -> Self {
        self.first = Some(button.plain().full());
        self
    }

    /// Adds a button to the line under the name.
    pub fn action(mut self, button: impl IntoElement) -> Self {
        self.actions.push(button.into_any_element());
        self
    }
}

impl ParentElement for SidePanel {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for SidePanel {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors;
        let close = self.close;
        let stands = self.mark.is_some() || !self.more.is_empty();
        let under = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .h(px(20.5))
            .children(self.mark)
            .children(self.more.into_iter().map(|words| {
                div()
                    .min_w_0()
                    .truncate()
                    .text_meta()
                    .text_color(colors.soft)
                    .child(words)
            }));
        let header = div()
            .flex()
            .flex_none()
            .items_start()
            .gap(px(8.0))
            .pt(px(12.0))
            .pl(px(20.0))
            .pr(px(12.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.0))
                    .child(div().text_name().line_height(px(20.0)).child(self.title))
                    .when(stands, |this| this.child(under))
                    .children(self.about.map(|words| {
                        let about = div().mt(px(3.0)).mb(px(1.5)).text_meta();
                        about.text_color(colors.soft).child(words)
                    })),
            )
            .child(
                Button::new("panel-close", "")
                    .quiet()
                    .icon_only(icons::X)
                    .on_click(move |_, window, cx| close(window, cx)),
            );
        // One line of buttons stands nearer to the other than to what is over them.
        let over = if self.first.is_some() { 6.0 } else { 12.0 };
        let actions = div()
            .flex()
            .flex_wrap()
            .flex_none()
            .gap(px(6.0))
            .pt(px(over))
            .pl(px(20.0))
            .pr(px(12.0));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(SIDE_PANEL_WIDTH))
            .min_h_0()
            .border_l_1()
            .border_color(colors.line)
            .bg(colors.band)
            .text_body()
            .line_height(px(20.0))
            .text_color(colors.ink)
            .child(header)
            .children(self.known)
            .children(
                self.first
                    .map(|first| div().flex_none().pt(px(12.0)).px(px(20.0)).child(first)),
            )
            .when(!self.actions.is_empty(), |this| {
                this.child(actions.children(self.actions))
            })
            .children(self.children)
    }
}

/// Why Meta said no, in a red box for a side panel.
pub fn reason_box(words: impl Into<SharedString>, cx: &App) -> Div {
    let colors = cx.theme().colors;
    div()
        .flex_none()
        .mt(px(10.0))
        .mx(px(20.0))
        .px(px(11.0))
        .py(px(8.0))
        .rounded(px(CORNER_CONTROL))
        .border_1()
        .border_color(colors.bad_line)
        .bg(colors.bad_fill)
        .text_body()
        .line_height(px(20.0))
        .text_color(colors.ink)
        .child(words.into())
}
