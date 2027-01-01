//! What stands at the right of a list about the marked row.

use std::rc::Rc;

use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles, icons, sizes::CORNER_CONTROL};
use gpui::{
    AnyElement, App, Div, IntoElement, RenderOnce, SharedString, Window, div, prelude::*, px,
};

use super::{dialog::Close, state_mark::StateMark};

/// How wide a side panel is.
pub const SIDE_PANEL_WIDTH: f32 = 334.0;

/// The panel at the right of a list: a name with a cross, how it stands, its buttons, and
/// whatever more is added as children. Keep 20 px free at both sides of a child.
#[derive(IntoElement)]
pub struct SidePanel {
    title: SharedString,
    close: Close,
    mark: Option<StateMark>,
    more: Option<SharedString>,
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
            more: None,
            actions: Vec::new(),
            children: Vec::new(),
        }
    }

    /// How it stands, under the name.
    pub fn mark(mut self, mark: StateMark) -> Self {
        self.mark = Some(mark);
        self
    }

    /// Small quiet words beside how it stands, or under the name.
    pub fn more(mut self, words: impl Into<SharedString>) -> Self {
        self.more = Some(words.into());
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
        let stands = self.mark.is_some() || self.more.is_some();
        let under = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .h(px(20.5))
            .children(self.mark)
            .children(self.more.map(|words| {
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
                    .when(stands, |this| this.child(under)),
            )
            .child(
                Button::new("panel-close", "")
                    .quiet()
                    .icon_only(icons::X)
                    .on_click(move |_, window, cx| close(window, cx)),
            );
        let actions = div()
            .flex()
            .flex_none()
            .gap(px(6.0))
            .pt(px(12.0))
            .px(px(20.0));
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
