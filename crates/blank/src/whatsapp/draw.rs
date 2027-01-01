//! How the frame of WhatsApp looks: the title row with its tabs, the top of a page, and the
//! room for a side panel.

use std::rc::Rc;

use blank_theme::ActiveTheme;
use blank_ui::{BackLink, TextStyles, icons, sizes};
use gpui::{
    App, Context, Div, FontWeight, IntoElement, Render, RenderOnce, Window, div, prelude::*, px,
    svg,
};

use super::frame::AnyPlace;
use super::logo::logo;
use super::view::Opened;
use super::{Kind, Place, Tab, WhatsAppView};
use crate::list_choices::grouped;

/// The height of the title row, and of the top of a page.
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

/// The arrow that leads back, as a quiet square of 28.
pub(super) fn back_arrow(cx: &mut Context<WhatsAppView>) -> impl IntoElement {
    let colors = cx.theme().colors;
    div()
        .id("whatsapp-back")
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(sizes::CONTROL_HEIGHT))
        .rounded(px(sizes::CORNER_CONTROL))
        .cursor_pointer()
        .hover(move |style| style.bg(colors.fill))
        .on_click(cx.listener(|this, _, _, cx| this.back(cx)))
        .child(
            svg()
                .data(icons::ARROW_LEFT)
                .size(px(16.0))
                .text_color(colors.soft),
        )
}

impl WhatsAppView {
    /// The tabs there are. Calls need a number that is only in Blank, and the catalog has to
    /// be set up.
    fn tabs(&self) -> impl Iterator<Item = Tab> + use<> {
        let standing = self.standing.as_ref();
        let calls = standing.is_none_or(|now| now.numbers.iter().any(|one| !one.on_phone));
        let catalog = standing.is_none_or(|now| now.counts.products.is_some());
        Tab::ALL.into_iter().filter(move |tab| match tab {
            Tab::Calls => calls,
            Tab::Catalog => catalog,
            _ => true,
        })
    }

    /// The count after the name of a tab, and whether it waits for somebody.
    fn tab_count(&self, tab: Tab) -> Option<(u64, bool)> {
        let counts = &self.standing.as_ref()?.counts;
        let (count, waits) = match tab {
            Tab::Chats => (counts.not_answered, true),
            Tab::Calls => (counts.missed, true),
            Tab::Templates => (counts.templates, false),
            Tab::Flows => (counts.flows, false),
            Tab::Campaigns => (counts.campaigns, false),
            Tab::Links => (counts.links + counts.signup_links_on, false),
            Tab::Catalog => (counts.products?, false),
            Tab::Insights => return None,
        };
        (count > 0 || !waits).then_some((count, waits))
    }

    /// One tab of the title row, with a line under the one that shows.
    fn tab_button(&self, tab: Tab, shown: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        div()
            .id(("whatsapp-tab", tab as usize))
            .flex()
            .flex_none()
            .gap(px(5.5))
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
            .when_some(self.tab_count(tab), |this, (count, waits)| {
                this.child(
                    div()
                        .text_color(if waits { colors.wait } else { colors.soft })
                        .font_weight(if waits {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .child(grouped(count)),
                )
            })
    }

    /// The title row: WhatsApp's name, its tabs, and the button of the tab that shows.
    fn title_row(&self, open: &Opened, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let shown = open.place.kind();
        let tabs: Vec<_> = self
            .tabs()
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
            .border_b_1()
            .border_color(colors.line)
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

    /// The top of a page: the way back, its name and its buttons.
    fn page_row(&self, open: &Opened, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .h(px(TOP_HEIGHT))
            .pl(px(18.0))
            .pr(px(20.0))
            .border_b_1()
            .border_color(colors.line)
            .child(back_arrow(cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ml(px(-2.0))
                    .text_title()
                    .text_color(colors.ink)
                    .truncate()
                    .child(open.title(cx)),
            )
            .child(PlaceButtons {
                view: open.view.clone(),
                gap: 8.0,
            })
    }

    /// The top of the pages that connect a number: a name, and over it the way back to
    /// Settings when they were opened there.
    fn connect_top(&self, open: &Opened, cx: &mut Context<Self>) -> Div {
        let from_settings = self.marks_settings();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .px(px(26.0))
            .pt(px(if from_settings { 18.0 } else { 16.0 }))
            .when(from_settings, |this| {
                this.child(
                    div().flex().mb(px(6.0)).child(
                        BackLink::new("whatsapp-back", "Settings")
                            .on_click(cx.listener(|this, _, _, cx| this.back(cx))),
                    ),
                )
            })
            .child(
                div()
                    .text_title()
                    .text_color(cx.theme().colors.ink)
                    .child(open.title(cx)),
            )
    }
}

impl Render for WhatsAppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        self.give_keyboard(window, cx);
        let root = div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .bg(colors.bg)
            .track_focus(&self.focus_handle);
        let Some(open) = self.in_window() else {
            return root;
        };
        let top = match (&open.place, open.place.kind()) {
            (Place::Connect { .. } | Place::MoveNumber { .. }, _) => self.connect_top(open, cx),
            (_, Kind::Page) => self.page_row(open, cx),
            _ => self.title_row(open, cx),
        };
        let side = open.side.as_ref().map(|(_, side)| side.view());
        root.child(top).child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .child(open.view.view()),
                )
                .children(side),
        )
    }
}
