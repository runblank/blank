//! Everyone with a phone number in the owner's lists, to start a chat with one of them.

use blank_theme::ActiveTheme;
use blank_ui::{Button, icons};
use gpui::{
    App, BoxShadow, Context, Div, Entity, EventEmitter, FontWeight, IntoElement, Render,
    ScrollHandle, SharedString, Subscription, Window, div, prelude::*, px,
};

use crate::whatsapp::parts::{FindEvent, FindField, FindKey, found};

/// Somebody with a phone number.
#[derive(Clone, PartialEq, Eq)]
pub struct Person {
    pub name: SharedString,
    pub phone: SharedString,
    /// The lists they are in.
    pub lists: Vec<String>,
}

/// What somebody did in the window.
#[derive(Clone, PartialEq, Eq)]
pub enum PeopleEvent {
    /// Other people are wanted: read the page again.
    Changed,
    /// A chat with this phone number.
    Chosen {
        phone: String,
    },
    NewGroup,
    Close,
}

/// The window that starts a chat.
pub struct People {
    find: Entity<FindField>,
    rows: Vec<Person>,
    /// How many people there are with the words searched for, once they have been read.
    total: Option<u64>,
    scroll: ScrollHandle,
    _heard: Subscription,
}

impl EventEmitter<PeopleEvent> for People {}

impl People {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let find =
            cx.new(|cx| FindField::new("Search a name or type a number", window, cx).width(292.0));
        let heard = cx.subscribe(&find, Self::searched);
        Self {
            find,
            rows: Vec::new(),
            total: None,
            scroll: ScrollHandle::new(),
            _heard: heard,
        }
    }

    pub fn words(&self, cx: &App) -> String {
        self.find.read(cx).words(cx).to_string()
    }

    /// Takes the people to show, and how many there are with the words searched for.
    pub fn set_people(&mut self, rows: Vec<Person>, total: u64, cx: &mut Context<Self>) {
        self.rows = rows;
        self.total = Some(total);
        cx.notify();
    }

    fn to_top(&self) {
        self.scroll.set_offset(gpui::Point::default());
    }

    fn searched(&mut self, _: Entity<FindField>, event: &FindEvent, cx: &mut Context<Self>) {
        match event {
            FindEvent::Changed => {
                self.to_top();
                cx.emit(PeopleEvent::Changed);
            }
            FindEvent::Key(FindKey::Enter) => {
                if let Some(first) = self.rows.first() {
                    self.choose(first.phone.to_string(), cx);
                }
            }
            FindEvent::Key(_) => {}
        }
    }

    fn choose(&self, phone: String, cx: &mut Context<Self>) {
        cx.emit(PeopleEvent::Chosen { phone });
    }

    /// One row: the name with the lists at the right, and the phone number under it.
    fn row(
        &self,
        id: usize,
        (name, lists, under): (SharedString, SharedString, SharedString),
        phone: String,
        words: &str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let colors = cx.theme().colors;
        div()
            .id(id)
            .flex()
            .flex_col()
            .h(px(58.0))
            .pt(px(8.0))
            .pl(px(20.0))
            .pr(px(14.0))
            .border_b_1()
            .border_color(colors.line)
            .cursor_pointer()
            .hover(|style| style.bg(colors.hover))
            .on_click(cx.listener(move |this, _, _, cx| this.choose(phone.clone(), cx)))
            .child(
                div()
                    .flex()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight(550.0))
                            .child(found(name, words, cx)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .max_w(px(260.0))
                            .truncate()
                            .text_size(px(12.0))
                            .text_color(colors.soft)
                            .child(lists),
                    ),
            )
            .child(
                div()
                    .mt(px(1.0))
                    .truncate()
                    .text_color(colors.soft)
                    .child(found(under, words, cx)),
            )
    }

    fn rows(&self, cx: &mut Context<Self>) -> Div {
        let words = self.words(cx);
        let list = div().flex().flex_col();
        if self.total != Some(0) {
            return list.children(self.rows.iter().enumerate().map(|(index, person)| {
                let said = (
                    person.name.clone(),
                    person.lists.join(", ").into(),
                    person.phone.clone(),
                );
                self.row(index, said, person.phone.to_string(), &words, cx)
                    .into_any_element()
            }));
        }
        list.child(
            div()
                .p(px(26.0))
                .text_color(cx.theme().colors.soft)
                .child("Nothing found."),
        )
    }

    fn close(cx: &mut Context<Self>) {
        cx.emit(PeopleEvent::Close);
    }
}

impl Render for People {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        div()
            .flex()
            .flex_col()
            .w(px(560.0))
            .h(px(600.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(colors.edge)
            .bg(colors.bg)
            .shadow(vec![
                BoxShadow::new(px(0.0), px(18.0), colors.shade).blur_radius(px(50.0)),
            ])
            .overflow_hidden()
            .text_size(px(13.0))
            .line_height(px(20.0))
            .text_color(colors.ink)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(52.0))
                    .pt(px(4.0))
                    .pl(px(20.0))
                    .pr(px(14.0))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(17.0))
                            .line_height(px(22.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("New chat"),
                    )
                    .child(
                        Button::new("new-group", "New group")
                            .plain()
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(PeopleEvent::NewGroup))),
                    )
                    .child(
                        Button::new("close", "Close")
                            .quiet()
                            .icon_only(icons::X)
                            .on_click(cx.listener(|_, _, _, cx| Self::close(cx))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(12.0))
                    .h(px(48.0))
                    .pb(px(9.0))
                    .px(px(20.0))
                    .border_b_1()
                    .border_color(colors.line)
                    .child(self.find.clone()),
            )
            .child(
                div()
                    .id("people")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(self.rows(cx)),
            )
    }
}
