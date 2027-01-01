//! WhatsApp in Settings: the numbers and what belongs to all of them.

mod account_rows;
pub(super) mod attempt;
pub mod blocked;
pub mod connect;
pub(in crate::whatsapp) mod doing;
pub mod move_number;
mod number_name;
mod number_row;
pub mod profile;
mod steps;
mod where_used;

use blank_protocol::whatsapp::WhatsAppNews;
use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use gpui::{
    App, Context, Div, Entity, IntoElement, Render, Subscription, Window, div, prelude::*, px,
};

use account_rows::AccountRows;
use number_row::NumberRow;

use crate::whatsapp::{Frame, Place, PlaceView, parts::Trouble};

/// The height of a line of text in a row.
const LINE: f32 = 20.0;

/// The connected numbers.
pub struct Numbers {
    frame: Frame,
    rows: Vec<Entity<NumberRow>>,
    account: Entity<AccountRows>,
    _standing: Option<Subscription>,
}

impl Numbers {
    pub fn new(frame: Frame, cx: &mut Context<Self>) -> Self {
        let standing = frame.store().cloned().map(|store| {
            cx.observe(&store, |this, _, cx| {
                this.match_rows(cx);
                cx.notify();
            })
        });
        let account = cx.new(|cx| AccountRows::new(frame.clone(), cx));
        let mut this = Self {
            frame,
            rows: Vec::new(),
            account,
            _standing: standing,
        };
        this.match_rows(cx);
        this
    }

    /// Gives every connected number its row. What somebody does in a row goes on.
    fn match_rows(&mut self, cx: &mut Context<Self>) {
        let standing = self
            .frame
            .store()
            .and_then(|store| store.read(cx).whatsapp());
        let Some(numbers) = standing.map(|standing| standing.numbers.clone()) else {
            return;
        };
        let old = std::mem::take(&mut self.rows);
        for number in numbers {
            let same = |row: &&Entity<NumberRow>| row.read(cx).number.name == number.name;
            let row = match old.iter().find(same).cloned() {
                Some(row) => {
                    row.update(cx, |row, cx| {
                        if row.number != number {
                            row.number = number;
                            cx.notify();
                        }
                    });
                    row
                }
                None => cx.new(|_| NumberRow::new(number, self.frame.clone())),
            };
            self.rows.push(row);
        }
    }
}

/// A row of Settings with a line above it, and `room` above and under what stands in it.
pub(in crate::whatsapp) fn setting_row(room: f32, cx: &App) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(20.0))
        .py(px(room))
        .border_t_1()
        .border_color(cx.theme().colors.line)
        .text_body()
        .line_height(px(LINE))
}

impl PlaceView for Numbers {
    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        self.account.update(cx, |rows, cx| rows.heard(news, cx));
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        let rows = self.rows.iter();
        let open = |row: &&Entity<NumberRow>| row.update(cx, |row, cx| row.dismiss(cx));
        rows.filter(open).count() > 0
    }
}

impl Render for Numbers {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let another = self.frame.opens(
            "connect-another",
            "Connect another number",
            Place::Connect { again: None },
        );
        let standing = self
            .frame
            .store()
            .and_then(|store| store.read(cx).whatsapp());
        let trouble = standing.and_then(Trouble::of_account);
        let trouble = trouble.map(|trouble| div().mb(px(4.0)).child(trouble.notice(&self.frame)));
        div()
            .flex()
            .flex_col()
            .children(trouble)
            .children(self.rows.iter().cloned())
            .child(setting_row(14.0, cx).child(another.plain()))
            .child(self.account.clone())
    }
}
