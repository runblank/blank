//! Everyone with a phone number in the owner's lists, to start a chat with one of them, or
//! with a number that is in none of the lists.

use blank_theme::ActiveTheme;
use blank_ui::{Button, PickChoice, PickList, PickListEvent, icons};
use gpui::{
    App, BoxShadow, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    IntoElement, Render, ScrollHandle, SharedString, Subscription, Window, div, prelude::*, px,
};

use crate::whatsapp::{
    Somebody,
    parts::{
        FindEvent, FindField, FindKey, Pages, PagesEvent, amount::count, found, written_phone,
    },
};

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
    Chosen(Somebody),
    NewGroup,
    Close,
}

/// The window that starts a chat.
pub struct People {
    find: Entity<FindField>,
    pages: Entity<Pages>,
    from: Entity<PickList>,
    /// The numbers of the business to choose from.
    numbers: Vec<String>,
    rows: Vec<Person>,
    /// How many people there are with the words searched for, once they have been read.
    total: Option<u64>,
    everyone: u64,
    scroll: ScrollHandle,
    _heard: [Subscription; 3],
}

impl EventEmitter<PeopleEvent> for People {}

impl People {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let find =
            cx.new(|cx| FindField::new("Search a name or type a number", window, cx).width(292.0));
        let pages = cx.new(|_| Pages::narrow());
        let from = cx.new(|cx| PickList::new(window, cx).with_no_none().with_search(false));
        let heard = [
            cx.subscribe(&find, Self::searched),
            cx.subscribe(&pages, |this, _, event, cx| {
                let PagesEvent::Changed = event;
                this.to_top();
                cx.emit(PeopleEvent::Changed);
            }),
            cx.subscribe(&from, |_, from, event, cx| {
                if let PickListEvent::Picked(Some(key)) = event {
                    let key = key.clone();
                    from.update(cx, |from, cx| from.set_chosen(Some(key), cx));
                }
            }),
        ];
        Self {
            find,
            pages,
            from,
            numbers: Vec::new(),
            rows: Vec::new(),
            total: None,
            everyone: 0,
            scroll: ScrollHandle::new(),
            _heard: heard,
        }
    }

    /// Says from which numbers of the business somebody can be written to. The first is taken
    /// as long as no other one was chosen.
    pub fn set_numbers(&mut self, numbers: Vec<String>, cx: &mut Context<Self>) {
        if self.numbers == numbers {
            return;
        }
        let choices = numbers.iter();
        let choices = choices.map(|name| PickChoice::new(name.clone(), name.clone()));
        let choices = choices.collect();
        self.from.update(cx, |from, cx| {
            from.set_choices(choices, cx);
            if !numbers
                .iter()
                .any(|name| from.chosen() == Some(name.as_str()))
            {
                from.set_chosen(numbers.first().cloned().map(Into::into), cx);
            }
        });
        self.numbers = numbers;
    }

    pub fn words(&self, cx: &App) -> String {
        self.find.read(cx).words(cx).to_string()
    }

    /// Which people are shown: how many come before them, and how many at most.
    pub fn shown(&self, cx: &App) -> (u64, u64) {
        let pages = self.pages.read(cx);
        (pages.offset(), pages.limit())
    }

    /// Takes the people of the page shown, how many there are with the words searched for and
    /// how many in all. Says whether the page is gone and has to be read again.
    pub fn set_people(
        &mut self,
        rows: Vec<Person>,
        total: u64,
        everyone: u64,
        cx: &mut Context<Self>,
    ) -> bool {
        self.rows = rows;
        self.total = Some(total);
        self.everyone = everyone;
        cx.notify();
        self.pages
            .update(cx, |pages, cx| pages.set_total(total, cx))
    }

    fn to_top(&self) {
        self.scroll.set_offset(gpui::Point::default());
    }

    fn searched(&mut self, _: Entity<FindField>, event: &FindEvent, cx: &mut Context<Self>) {
        match event {
            FindEvent::Changed => {
                self.pages.update(cx, |pages, cx| pages.restart(cx));
                self.to_top();
                cx.emit(PeopleEvent::Changed);
            }
            FindEvent::Key(FindKey::Enter) => {
                let typed = self.words(cx);
                if let Some(first) = self.rows.first() {
                    self.choose(first.name.to_string(), first.phone.to_string(), cx);
                } else if self.total == Some(0) && is_whole_number(&typed) {
                    self.choose(String::new(), typed, cx);
                }
            }
            FindEvent::Key(_) => {}
        }
    }

    fn choose(&self, name: String, phone: String, cx: &mut Context<Self>) {
        let number = self.from.read(cx).chosen().unwrap_or_default().to_string();
        cx.emit(PeopleEvent::Chosen(Somebody {
            name,
            phone,
            number,
        }));
    }

    /// One row: the name with the lists at the right, and the phone number under it.
    fn row(
        &self,
        id: usize,
        (name, lists, under): (SharedString, SharedString, SharedString),
        (named, phone): (String, String),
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
            .on_click(
                cx.listener(move |this, _, _, cx| this.choose(named.clone(), phone.clone(), cx)),
            )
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
                    written_phone(&person.phone).into(),
                );
                let to = (person.name.to_string(), person.phone.to_string());
                self.row(index, said, to, &words, cx).into_any_element()
            }));
        }
        let nothing = |said: &'static str, cx: &App| {
            div()
                .p(px(26.0))
                .text_color(cx.theme().colors.soft)
                .child(said)
        };
        if is_whole_number(&words) {
            let said = (words.clone().into(), "".into(), "Not in your lists".into());
            list.child(self.row(0, said, (String::new(), words), "", cx))
        } else if looks_like_number(&words) {
            list.child(nothing(
                "Enter the number with its country code, like +91 90000 12345.",
                cx,
            ))
        } else {
            list.child(nothing("Nothing found.", cx))
        }
    }

    fn close(cx: &mut Context<Self>) {
        cx.emit(PeopleEvent::Close);
    }
}

/// Whether somebody typed a number and not a name.
fn looks_like_number(words: &str) -> bool {
    let mut letters = words.chars();
    let begins = letters
        .next()
        .is_some_and(|first| first == '+' || first.is_ascii_digit());
    begins
        && letters.clone().count() >= 3
        && letters.all(|letter| letter.is_ascii_digit() || letter.is_whitespace() || letter == '-')
}

/// Whether the number has its country code and could be one.
fn is_whole_number(words: &str) -> bool {
    let digits = words.chars().filter(char::is_ascii_digit).count();
    looks_like_number(words) && words.starts_with('+') && (8..=15).contains(&digits)
}

impl Focusable for People {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.find.focus_handle(cx)
    }
}

impl Render for People {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let searched = !self.words(cx).is_empty();
        let all = self.total.unwrap_or_default();
        let count = match self.total {
            Some(total) if searched => format!("{} of {}", count(total), count(self.everyone)),
            Some(total) => format!("{} people", count(total)),
            None => String::new(),
        };
        let pages = self.pages.read(cx).is_shown();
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
                    .child(self.find.clone())
                    .when(!pages && all > 0, |this| {
                        this.child(
                            div()
                                .text_size(px(12.0))
                                .text_color(colors.soft)
                                .child(count),
                        )
                    }),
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
            .child(self.pages.clone())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.0))
                    .h(px(52.0))
                    .pl(px(20.0))
                    .pr(px(14.0))
                    .child(div().text_color(colors.soft).child("From"))
                    .child(div().w(px(112.0)).child(self.from.clone()))
                    .child(div().flex_1())
                    .child(
                        Button::new("cancel", "Cancel")
                            .plain()
                            .on_click(cx.listener(|_, _, _, cx| Self::close(cx))),
                    ),
            )
    }
}
