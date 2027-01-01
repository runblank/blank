//! How the frame of WhatsApp looks.

use std::rc::Rc;

use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use gpui::{App, Context, Div, IntoElement, Render, RenderOnce, Window, div, prelude::*, px};

use super::frame::AnyPlace;
use super::logo::logo;
use super::view::Opened;
use super::{Kind, Tab, WhatsAppView};

/// The height of the title row.
const TOP_HEIGHT: f32 = 56.0;

/// The buttons a place has at the right end of the row, drawn after the frame itself so that
/// the place can look at the frame.
#[derive(IntoElement)]
struct PlaceButtons {
    view: Rc<dyn AnyPlace>,
    gap: f32,
}

impl RenderOnce for PlaceButtons {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(self.gap))
            .children(self.view.buttons(window, cx))
    }
}

impl WhatsAppView {
    /// One tab of the title row, with a line under the one that shows.
    fn tab_button(&self, tab: Tab, shown: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        div()
            .id(("whatsapp-tab", tab as usize))
            .flex()
            .flex_none()
            .pb(px(3.0))
            .border_b(px(1.5))
            .border_color(if shown {
                colors.ink
            } else {
                gpui::transparent_black()
            })
            .text_button()
            .text_color(if shown { colors.ink } else { colors.soft })
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(move |style| style.text_color(colors.ink))
            .on_click(cx.listener(move |this, _, _, cx| this.open(tab.place(), cx)))
            .child(tab.name())
    }

    /// The title row: WhatsApp's name, its tabs, and the button of the tab that shows.
    fn title_row(&self, open: &Opened, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let shown = open.place.kind();
        let tabs: Vec<_> = Tab::ALL
            .into_iter()
            .map(|tab| {
                self.tab_button(tab, shown == Kind::Tab(tab), cx)
                    .into_any_element()
            })
            .collect();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(20.0))
            .h(px(TOP_HEIGHT))
            .pt(px(4.0))
            .pl(px(26.0))
            .pr(px(20.0))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(9.0))
                    .text_title()
                    .text_color(colors.ink)
                    .child(logo(px(22.0)))
                    .child("WhatsApp"),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .gap(px(18.0))
                    .pt(px(3.0))
                    .children(tabs),
            )
            .child(PlaceButtons {
                view: open.view.clone(),
                gap: 20.0,
            })
    }
}

impl Render for WhatsAppView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let root = div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .bg(colors.bg)
            .track_focus(&self.focus_handle);
        let Some(open) = &self.tab else {
            return root;
        };
        let top = self.title_row(open, cx);
        root.child(top).child(
            div().flex().flex_1().min_h_0().child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .child(open.view.view()),
            ),
        )
    }
}
